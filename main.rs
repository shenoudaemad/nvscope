use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

mod nvml;

const SITE: &str = include_str!("site.html");

#[derive(Clone, Debug)]
struct Release {
    os: String,
    version: String,
    branch: String,
    date: String,
    chips: usize,
}

#[derive(Default, Clone, Debug)]
struct Card {
    name: String,
    wname: String,
    linux: Vec<usize>,
    windows: Vec<usize>,
}

struct Db {
    releases: Vec<Release>,
    cards: BTreeMap<String, Card>,
}

fn vkey(v: &str) -> Vec<u64> {
    v.split(|c: char| !c.is_ascii_digit())
        .filter(|s| !s.is_empty())
        .map(|s| s.parse::<u64>().unwrap_or(0))
        .collect()
}

fn branch_of(v: &str) -> String {
    v.split('.').next().unwrap_or(v).to_string()
}

fn norm_dev(s: &str) -> Option<String> {
    let t = s.trim().trim_start_matches("0x").trim_start_matches("0X");
    let t = t.rsplit(':').next().unwrap_or(t);
    if t.len() == 4 && t.chars().all(|c| c.is_ascii_hexdigit()) {
        Some(t.to_uppercase())
    } else {
        None
    }
}

impl Db {
    fn new() -> Db {
        Db { releases: Vec::new(), cards: BTreeMap::new() }
    }

    fn card_mut(&mut self, dev: &str) -> &mut Card {
        self.cards.entry(dev.to_string()).or_insert_with(Card::default)
    }

    fn add_linux(&mut self, version: &str, date: &str, chips: &Value) {
        let idx = self.releases.len();
        let mut n = 0usize;
        if let Some(arr) = chips.get("chips").and_then(|c| c.as_array()) {
            for ch in arr {
                let dev = match ch.get("devid").and_then(|d| d.as_str()).and_then(norm_dev) {
                    Some(d) => d,
                    None => continue,
                };
                let name = ch.get("name").and_then(|v| v.as_str()).unwrap_or("").to_string();
                // A chip carrying a legacybranch is only listed for an older driver
                // branch; this release does not drive it. Counting it as supported
                // would be wrong.
                let legacy = ch.get("legacybranch").and_then(|v| v.as_str()).map(|s| !s.is_empty()).unwrap_or(false);
                let c = self.card_mut(&dev);
                if c.name.is_empty() {
                    c.name = name;
                }
                if !legacy {
                    c.linux.push(idx);
                    n += 1;
                }
            }
        }
        self.releases.push(Release {
            os: "linux".into(),
            version: version.into(),
            branch: branch_of(version),
            date: date.into(),
            chips: n,
        });
    }

    fn add_windows(&mut self, version: &str, date: &str, infs: &[(String, String)]) {
        // infs: (filename, text)
        let idx = self.releases.len();
        let mut devs: BTreeSet<String> = BTreeSet::new();
        let mut names: BTreeMap<String, String> = BTreeMap::new();
        for (_f, text) in infs {
            for line in text.lines() {
                let up = line.to_uppercase();
                if let Some(pos) = up.find("VEN_10DE&DEV_") {
                    let rest = &up[pos + 13..];
                    let id: String = rest.chars().take(4).collect();
                    if id.len() == 4 && id.chars().all(|c| c.is_ascii_hexdigit()) {
                        devs.insert(id.clone());
                    }
                }
                // string table: NVIDIA_DEV.2482 = "NVIDIA GeForce RTX 3070"
                if let Some(p) = up.find("NVIDIA_DEV.") {
                    let after = &line[p + 11..];
                    let id: String = after.chars().take(4).collect();
                    if id.len() == 4 && id.chars().all(|c| c.is_ascii_hexdigit()) {
                        if let (Some(a), Some(b)) = (line.find('"'), line.rfind('"')) {
                            if b > a + 1 {
                                names.entry(id.to_uppercase()).or_insert_with(|| line[a + 1..b].to_string());
                            }
                        }
                    }
                }
            }
        }
        for d in &devs {
            let c = self.card_mut(d);
            if c.wname.is_empty() {
                if let Some(n) = names.get(d) {
                    c.wname = n.clone();
                }
            }
            c.windows.push(idx);
        }
        self.releases.push(Release {
            os: "windows".into(),
            version: version.into(),
            branch: branch_of(version),
            date: date.into(),
            chips: devs.len(),
        });
    }

    fn order(&mut self) {
        let mut remap: Vec<usize> = vec![0; self.releases.len()];
        let mut order: Vec<usize> = (0..self.releases.len()).collect();
        // Order by driver version, not by package date: long-lived branches such as
        // 580.196.11 get security rebuilds long after a newer branch ships, and date
        // order would make the support timeline read backwards.
        order.sort_by(|&a, &b| {
            vkey(&self.releases[a].version)
                .cmp(&vkey(&self.releases[b].version))
                .then(self.releases[a].os.cmp(&self.releases[b].os))
        });
        for (newpos, oldpos) in order.iter().enumerate() {
            remap[*oldpos] = newpos;
        }
        let old = std::mem::take(&mut self.releases);
        let mut sorted: Vec<Option<Release>> = (0..old.len()).map(|_| None).collect();
        for (oldpos, r) in old.into_iter().enumerate() {
            sorted[remap[oldpos]] = Some(r);
        }
        self.releases = sorted.into_iter().flatten().collect();
        for c in self.cards.values_mut() {
            for i in c.linux.iter_mut() { *i = remap[*i]; }
            for i in c.windows.iter_mut() { *i = remap[*i]; }
            c.linux.sort_unstable();
            c.linux.dedup();
            c.windows.sort_unstable();
            c.windows.dedup();
        }
    }

    fn to_json(&self) -> Value {
        let rel: Vec<Value> = self.releases.iter().map(|r| json!({
            "os": r.os, "version": r.version, "branch": r.branch, "date": r.date, "chips": r.chips
        })).collect();
        let cards: Vec<Value> = self.cards.iter().map(|(dev, c)| json!({
            "dev": dev,
            "name": if c.name.is_empty() { c.wname.clone() } else { c.name.clone() },
            "win_name": c.wname,
            "linux": c.linux,
            "windows": c.windows,
        })).collect();
        json!({
            "schema": 1,
            "generated": now_utc(),
            "releases": rel,
            "cards": cards,
        })
    }

    fn from_json(v: &Value) -> Db {
        let mut db = Db::new();
        if let Some(rel) = v.get("releases").and_then(|x| x.as_array()) {
            for r in rel {
                db.releases.push(Release {
                    os: r["os"].as_str().unwrap_or("").to_string(),
                    version: r["version"].as_str().unwrap_or("").to_string(),
                    branch: r["branch"].as_str().unwrap_or("").to_string(),
                    date: r["date"].as_str().unwrap_or("").to_string(),
                    chips: r["chips"].as_u64().unwrap_or(0) as usize,
                });
            }
        }
        if let Some(cards) = v.get("cards").and_then(|x| x.as_array()) {
            for c in cards {
                let dev = c["dev"].as_str().unwrap_or("").to_string();
                if dev.is_empty() { continue; }
                let get = |k: &str| -> Vec<usize> {
                    c.get(k).and_then(|x| x.as_array()).map(|a| a.iter().filter_map(|i| i.as_u64()).map(|i| i as usize).collect()).unwrap_or_default()
                };
                db.cards.insert(dev, Card {
                    name: c["name"].as_str().unwrap_or("").to_string(),
                    wname: c["win_name"].as_str().unwrap_or("").to_string(),
                    linux: get("linux"),
                    windows: get("windows"),
                });
            }
        }
        db
    }

    fn os_releases(&self, os: &str) -> Vec<usize> {
        (0..self.releases.len()).filter(|&i| self.releases[i].os == os).collect()
    }

    fn support(&self, c: &Card, os: &str) -> Vec<usize> {
        match os {
            "linux" => c.linux.clone(),
            _ => c.windows.clone(),
        }
    }

    fn dropped_at(&self, c: &Card, os: &str) -> Option<usize> {
        let sup = self.support(c, os);
        let all = self.os_releases(os);
        let last = *sup.last()?;
        let pos = all.iter().position(|&i| i == last)?;
        if pos + 1 < all.len() { Some(all[pos + 1]) } else { None }
    }
}

fn now_utc() -> String {
    let d = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_secs();
    let days = d / 86400;
    let mut y = 1970i64;
    let mut rem = days as i64;
    loop {
        let leap = (y % 4 == 0 && y % 100 != 0) || y % 400 == 0;
        let dy = if leap { 366 } else { 365 };
        if rem < dy { break; }
        rem -= dy;
        y += 1;
    }
    let leap = (y % 4 == 0 && y % 100 != 0) || y % 400 == 0;
    let mdays = [31, if leap { 29 } else { 28 }, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
    let mut m = 0;
    for (i, dm) in mdays.iter().enumerate() {
        if rem < *dm as i64 { m = i + 1; break; }
        rem -= *dm as i64;
    }
    format!("{:04}-{:02}-{:02}", y, m, rem + 1)
}

fn load_dates(path: &Path) -> BTreeMap<String, String> {
    let mut m = BTreeMap::new();
    if let Ok(s) = fs::read_to_string(path) {
        if let Ok(v) = serde_json::from_str::<Value>(&s) {
            if let Some(o) = v.as_object() {
                for (k, val) in o {
                    if let Some(s) = val.as_str() { m.insert(k.clone(), s.to_string()); }
                }
            }
        }
    }
    m
}

fn cmd_build(args: &[String]) {
    let mut linux_dir = None;
    let mut win_dir = None;
    let mut out = "nvscope.json".to_string();
    let mut dates_path = "data/release-dates.json".to_string();
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--linux" => { linux_dir = Some(PathBuf::from(&args[i + 1])); i += 2; }
            "--windows" => { win_dir = Some(PathBuf::from(&args[i + 1])); i += 2; }
            "-o" | "--out" => { out = args[i + 1].clone(); i += 2; }
            "--dates" => { dates_path = args[i + 1].clone(); i += 2; }
            _ => { i += 1; }
        }
    }
    let dates = load_dates(Path::new(&dates_path));
    let mut db = Db::new();
    if let Some(dir) = linux_dir {
        let mut items: Vec<(String, PathBuf)> = Vec::new();
        if let Ok(rd) = fs::read_dir(&dir) {
            for e in rd.flatten() {
                let p = e.path();
                if p.extension().and_then(|x| x.to_str()) == Some("json") {
                    let ver = p.file_stem().unwrap_or_default().to_string_lossy().to_string();
                    items.push((ver, p));
                }
            }
        }
        items.sort_by(|a, b| vkey(&a.0).cmp(&vkey(&b.0)));
        for (ver, p) in items {
            if let Ok(s) = fs::read_to_string(&p) {
                if let Ok(v) = serde_json::from_str::<Value>(&s) {
                    let d = dates.get(&format!("linux:{}", ver)).cloned().unwrap_or_default();
                    db.add_linux(&ver, &d, &v);
                }
            }
        }
    }
    if let Some(dir) = win_dir {
        let mut items: Vec<(String, PathBuf)> = Vec::new();
        if let Ok(rd) = fs::read_dir(&dir) {
            for e in rd.flatten() {
                let p = e.path();
                if p.is_dir() {
                    items.push((p.file_name().unwrap_or_default().to_string_lossy().to_string(), p));
                }
            }
        }
        items.sort_by(|a, b| vkey(&a.0).cmp(&vkey(&b.0)));
        for (ver, p) in items {
            let mut infs = Vec::new();
            if let Ok(rd) = fs::read_dir(&p) {
                for e in rd.flatten() {
                    let q = e.path();
                    if q.extension().and_then(|x| x.to_str()).map(|x| x.eq_ignore_ascii_case("inf")).unwrap_or(false) {
                        if let Ok(t) = fs::read_to_string(&q) {
                            infs.push((q.file_name().unwrap_or_default().to_string_lossy().to_string(), t));
                        }
                    }
                }
            }
            if infs.is_empty() { continue; }
            let d = dates.get(&format!("windows:{}", ver)).cloned().unwrap_or_default();
            db.add_windows(&ver, &d, &infs);
        }
    }
    db.order();
    let j = db.to_json();
    if let Some(parent) = Path::new(&out).parent() {
        let _ = fs::create_dir_all(parent);
    }
    fs::write(&out, serde_json::to_string(&j).unwrap()).expect("write db");
    eprintln!("built {} releases, {} cards -> {}", db.releases.len(), db.cards.len(), out);
}

fn load_db(path: &str) -> Db {
    let s = fs::read_to_string(path).unwrap_or_else(|_| panic!("cannot read {} (run nvscope build first)", path));
    let v: Value = serde_json::from_str(&s).expect("bad json");
    Db::from_json(&v)
}

fn find_cards<'a>(db: &'a Db, q: &str) -> Vec<(String, &'a Card)> {
    let ql = q.to_lowercase();
    let dev = norm_dev(q);
    let mut out = Vec::new();
    for (d, c) in &db.cards {
        if c.name.to_lowercase().contains(&ql) || c.wname.to_lowercase().contains(&ql) {
            out.push((d.clone(), c));
        }
    }
    if out.is_empty() {
        if let Some(x) = dev {
            for (d, c) in &db.cards {
                if *d == x { out.push((d.clone(), c)); }
            }
        }
    }
    out
}

fn fmt_rel(r: &Release) -> String {
    format!("{} {} ({})", r.os, r.version, if r.date.is_empty() { "?" } else { &r.date })
}

fn print_card(db: &Db, dev: &str, c: &Card) {
    let title = if c.name.is_empty() { c.wname.clone() } else { c.name.clone() };
    println!("{}  [10DE:{}]", title, dev);
    if !c.wname.is_empty() && c.wname != c.name {
        println!("  windows name: {}", c.wname);
    }
    for os in ["linux", "windows"] {
        let all = db.os_releases(os);
        let sup = db.support(c, os);
        if sup.is_empty() {
            println!("  {:7}  not listed in any indexed release", os);
            continue;
        }
        let first = &db.releases[sup[0]];
        let last = &db.releases[*sup.last().unwrap()];
        let state = match db.dropped_at(c, os) {
            Some(i) => format!("DROPPED at {}", db.releases[i].version),
            None => "still supported in newest indexed release".to_string(),
        };
        println!("  {:7}  {}/{} releases   first {}   last {}   {}", os, sup.len(), all.len(), first.version, last.version, state);
        // gaps
        let set: BTreeSet<usize> = sup.iter().cloned().collect();
        let lo = sup[0];
        let hi = *sup.last().unwrap();
        let gaps: Vec<String> = all.iter().filter(|i| **i >= lo && **i <= hi && !set.contains(i)).map(|i| db.releases[*i].version.clone()).collect();
        if !gaps.is_empty() {
            println!("           gaps inside that range: {}", gaps.join(", "));
        }
    }
}

fn main() {
    // `nvscope releases | head` closes stdout early; that is not a crash worth a
    // backtrace, so exit quietly on a broken pipe and keep every other panic.
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        if format!("{}", info).contains("Broken pipe") {
            std::process::exit(0);
        }
        default_hook(info);
    }));
    let args: Vec<String> = std::env::args().skip(1).collect();
    let dbp = std::env::var("NVSCOPE_DB").unwrap_or_else(|_| "nvscope.json".to_string());
    let cmd = args.get(0).map(|s| s.as_str()).unwrap_or("help");
    let rest: Vec<String> = args.iter().skip(1).cloned().collect();
    match cmd {
        "build" => cmd_build(&rest),
        "releases" => {
            let db = load_db(&dbp);
            for r in &db.releases {
                println!("{:<8} {:<12} branch {:<4} {:<12} {:>5} devices", r.os, r.version, r.branch, if r.date.is_empty() { "?" } else { &r.date }, r.chips);
            }
        }
        "card" => {
            let db = load_db(&dbp);
            let q = rest.join(" ");
            let hits = find_cards(&db, &q);
            if hits.is_empty() {
                println!("no card matches {:?}", q);
                return;
            }
            println!("{} card(s) match {:?}\n", hits.len(), q);
            for (dev, c) in hits.iter().take(12) {
                print_card(&db, dev, c);
                println!();
            }
        }
        "dropped" => {
            let db = load_db(&dbp);
            let os = if rest.iter().any(|a| a == "windows") { "windows" } else { "linux" };
            let mut by_ver: BTreeMap<String, Vec<(String, String)>> = BTreeMap::new();
            for (dev, c) in &db.cards {
                if let Some(i) = db.dropped_at(c, os) {
                    let name = if c.name.is_empty() { c.wname.clone() } else { c.name.clone() };
                    by_ver.entry(db.releases[i].version.clone()).or_default().push((dev.clone(), name));
                }
            }
            for (ver, mut v) in by_ver {
                v.sort();
                println!("dropped in {} ({} devices):", ver, v.len());
                for (d, n) in v.iter().take(15) {
                    println!("   10DE:{}  {}", d, n);
                }
                if v.len() > 15 { println!("   ... {} more", v.len() - 15); }
            }
        }
        "compare" => {
            let db = load_db(&dbp);
            let os = if rest.iter().any(|a| a == "windows") { "windows" } else { "linux" };
            let vers: Vec<&String> = rest.iter().filter(|a| !a.starts_with("--")).collect();
            if vers.len() < 2 { println!("usage: nvscope compare <old> <new> [--os linux|windows]"); return; }
            let idx = |v: &str| db.releases.iter().position(|r| r.os == os && r.version == v);
            let (a, b) = match (idx(vers[0]), idx(vers[1])) {
                (Some(a), Some(b)) => (a, b),
                _ => { println!("one of those versions is not in the index for {}", os); return; }
            };
            let mut added = Vec::new();
            let mut removed = Vec::new();
            for (dev, c) in &db.cards {
                let sa = db.support(c, os).contains(&a);
                let sb = db.support(c, os).contains(&b);
                let n = if c.name.is_empty() { c.wname.clone() } else { c.name.clone() };
                if !sa && sb { added.push((dev.clone(), n.clone())); }
                if sa && !sb { removed.push((dev.clone(), n.clone())); }
            }
            println!("{} {} -> {}: {} added, {} removed", os, vers[0], vers[1], added.len(), removed.len());
            for (d, n) in removed.iter().take(20) { println!("  - 10DE:{} {}", d, n); }
            if removed.len() > 20 { println!("  ... {} more removed", removed.len() - 20); }
            for (d, n) in added.iter().take(10) { println!("  + 10DE:{} {}", d, n); }
        }
        "next" => {
            let db = load_db(&dbp);
            for os in ["linux", "windows"] {
                let all = db.os_releases(os);
                if all.len() < 2 { continue; }
                let last = *all.last().unwrap();
                let prev = all[all.len() - 2];
                let mut lost = Vec::new();
                for (dev, c) in &db.cards {
                    let s = db.support(c, os);
                    if s.contains(&prev) && !s.contains(&last) {
                        let n = if c.name.is_empty() { c.wname.clone() } else { c.name.clone() };
                        lost.push((dev.clone(), n.clone()));
                    }
                }
                println!("{}: {} -> {} drops {} device(s)", os, db.releases[prev].version, db.releases[last].version, lost.len());
                for (d, n) in lost.iter().take(20) { println!("   10DE:{}  {}", d, n); }
            }
        }
        "local" => {
            match local_driver() {
                Some((ver, os)) => {
                    println!("installed driver: {} ({})", ver, os);
                    let db = load_db(&dbp);
                    if let Some(i) = db.releases.iter().position(|r| r.os == os && r.version == ver) {
                        println!("exact match in index: {} ({})", db.releases[i].version, db.releases[i].date);
                    } else if let Some(b) = ver.split('.').next() {
                        let same: Vec<String> = db.releases.iter().filter(|r| r.os == os && r.branch == b).map(|r| r.version.clone()).collect();
                        if same.is_empty() {
                            println!("branch {} is not in the index (index covers a sample of releases)", b);
                        } else {
                            println!("branch {} indexed releases: {}", b, same.join(", "));
                        }
                    }
                }
                None => println!("could not read the installed driver version on this machine (no /proc/driver/nvidia/version and NVML unavailable)"),
            }
        }
        "vram" => nvml::vram_report(),
        "export" => {
            let db = load_db(&dbp);
            let mut out = "docs/index.html".to_string();
            let mut i = 0;
            while i < rest.len() {
                if rest[i] == "--html" && i + 1 < rest.len() { out = rest[i + 1].clone(); i += 2; } else { i += 1; }
            }
            let data = serde_json::to_string(&db.to_json()).unwrap();
            let html = SITE.replace("/*__NV_DATA__*/null", &data);
            if let Some(p) = Path::new(&out).parent() { let _ = fs::create_dir_all(p); }
            fs::write(&out, html).expect("write html");
            eprintln!("wrote {}", out);
        }
        "ui" => {
            let db = load_db(&dbp);
            let mut port = 8777u16;
            let mut i = 0;
            while i < rest.len() {
                if rest[i] == "--port" && i + 1 < rest.len() { port = rest[i + 1].parse().unwrap_or(8777); i += 2; } else { i += 1; }
            }
            serve(&db, port);
        }
        "watch" => {
            let db = load_db(&dbp);
            let mut card_q: Option<String> = None;
            let mut driver: Option<String> = None;
            let mut os_flag: Option<String> = None;
            let mut target: Option<String> = None;
            let mut i = 0;
            while i < rest.len() {
                match rest[i].as_str() {
                    "--card" | "--gpu" => { card_q = Some(rest[i + 1].clone()); i += 2; }
                    "--driver" => { driver = Some(rest[i + 1].clone()); i += 2; }
                    "--os" => { os_flag = Some(rest[i + 1].clone()); i += 2; }
                    "--target" => { target = Some(rest[i + 1].clone()); i += 2; }
                    _ => { i += 1; }
                }
            }
            // 1. installed driver
            let local = local_driver();
            let installed: Option<(String, String)> = match (&driver, &local) {
                (Some(v), _) => Some((v.clone(), os_flag.clone().unwrap_or_else(|| "linux".into()))),
                (None, Some((v, o))) => Some((v.clone(), os_flag.clone().unwrap_or_else(|| o.to_string()))),
                (None, None) => None,
            };
            let os = installed.as_ref().map(|(_, o)| o.clone()).unwrap_or_else(|| "linux".into());
            // 2. which card
            let mut cards: Vec<(String, String)> = Vec::new();
            if let Some(q) = &card_q {
                for (d, c) in find_cards(&db, q) {
                    let n = if c.name.is_empty() { c.wname.clone() } else { c.name.clone() };
                    cards.push((d.clone(), n));
                }
            } else {
                for (d, n) in nvml::devices() {
                    if !d.is_empty() { cards.push((d, n)); }
                }
            }
            // 3. newest indexed release (offline: the index is local data)
            let all = db.os_releases(&os);
            let target_idx = match &target {
                Some(v) => db.releases.iter().position(|r| r.os == os && r.version == *v),
                None => all.last().copied(),
            };
            let mut unknown: Vec<String> = Vec::new();
            if installed.is_none() {
                unknown.push("installed driver version (no /proc/driver/nvidia/version and no NVML on this machine; pass --driver <version>)".into());
            }
            if cards.is_empty() {
                unknown.push("which GPU is installed (NVML found no device; pass --card 10DE:xxxx or --gpu <name>)".into());
            }
            if target_idx.is_none() {
                unknown.push(format!("the newest indexed {} release (index has none)", os));
            }
            if !unknown.is_empty() {
                println!("watch cannot answer yet. Missing:");
                for u in &unknown { println!("  - {}", u); }
                println!("\nIt will not guess. Nothing above is assumed.");
                return;
            }
            let (iver, _) = installed.clone().unwrap();
            let ti = target_idx.unwrap();
            let tver = db.releases[ti].version.clone();
            println!("watch: installed {} ({}) -> newest indexed {} ({})", iver, os, tver, db.releases[ti].date);
            if iver == tver {
                println!("You are on the newest indexed release; nothing to warn about.");
            }
            for (dev, name) in &cards {
                let c = match db.cards.get(dev) { Some(c) => c, None => { println!("\n{} [10DE:{}]: not in the index", name, dev); continue; } };
                let sup = db.support(c, &os);
                let in_installed = db.releases.iter().position(|r| r.os == os && r.version == iver).map(|i| sup.contains(&i));
                let in_target = sup.contains(&ti);
                println!("\n{}  [10DE:{}]", name, dev);
                match in_installed {
                    Some(true) => println!("  supported by your installed {}", iver),
                    Some(false) => println!("  NOT listed by your installed {}", iver),
                    None => println!("  installed {} is not one of the indexed releases; branch {} has {} indexed release(s)", iver, iver.split('.').next().unwrap_or("?"), db.os_releases(&os).iter().filter(|i| db.releases[**i].branch == *iver.split('.').next().unwrap_or("?")).count()),
                }
                if in_target {
                    println!("  supported by the newest indexed {}: safe on that axis", tver);
                } else {
                    let last = sup.last().map(|i| db.releases[*i].version.clone()).unwrap_or_else(|| "never".into());
                    println!("  WARNING: {} does not list this card. Last indexed release that does: {}", tver, last);
                    println!("  Updating to {} would drop driver support for this GPU.", tver);
                }
            }
        }
        "atlas" => {
            let db = load_db(&dbp);
            let mut os = "linux".to_string();
            let mut q: Option<String> = None;
            let mut since: Option<String> = None;
            let mut html: Option<String> = None;
            let mut csv = false;
            let mut limit: usize = 40;
            let mut i = 0;
            while i < rest.len() {
                match rest[i].as_str() {
                    "--os" => { os = rest[i + 1].clone(); i += 2; }
                    "--q" => { q = Some(rest[i + 1].clone()); i += 2; }
                    "--since" => { since = Some(rest[i + 1].clone()); i += 2; }
                    "--html" => { html = Some(rest[i + 1].clone()); i += 2; }
                    "--csv" => { csv = true; i += 1; }
                    "--all" => { limit = usize::MAX; i += 1; }
                    "--limit" => { limit = rest[i + 1].parse().unwrap_or(40); i += 2; }
                    _ => { i += 1; }
                }
            }
            let all = db.os_releases(&os);
            let start = match &since {
                Some(v) => db.releases.iter().position(|r| r.os == os && r.version == *v).unwrap_or(0),
                None => *all.first().unwrap_or(&0),
            };
            let cols: Vec<usize> = all.iter().cloned().filter(|i| *i >= start).collect();
            let mut rows: Vec<(String, String, Vec<bool>)> = Vec::new();
            for (dev, c) in &db.cards {
                let name = if c.name.is_empty() { c.wname.clone() } else { c.name.clone() };
                if let Some(qq) = &q {
                    let ql = qq.to_lowercase();
                    if !(name.to_lowercase().contains(&ql) || dev.to_lowercase().contains(&ql)) { continue; }
                }
                let sup = db.support(c, &os);
                if sup.is_empty() { continue; }
                rows.push((dev.clone(), name, cols.iter().map(|i| sup.contains(i)).collect()));
            }
            rows.sort_by(|a, b| a.1.cmp(&b.1).then(a.0.cmp(&b.0)));
            if let Some(path) = html {
                let mut out = String::new();
                out.push_str("<!doctype html><meta charset=utf-8><title>nvscope atlas</title>");
                out.push_str("<style>body{background:#0b0f14;color:#dbe6f2;font:13px ui-monospace,monospace;padding:20px}table{border-collapse:collapse}td,th{padding:2px 5px;border-bottom:1px solid #1e2a38}th{color:#7d8fa6;text-align:left}.y{color:#3ddc97}.n{color:#26313d}</style>");
                out.push_str(&format!("<h1 style=\"font-family:system-ui;font-size:20px\">nvscope atlas - {} releases, {} devices</h1><table><tr><th>device</th><th>name</th>", cols.len(), rows.len()));
                for i in &cols { out.push_str(&format!("<th>{}</th>", db.releases[*i].version)); }
                out.push_str("</tr>");
                for (dev, name, bits) in &rows {
                    out.push_str(&format!("<tr><td>10DE:{}</td><td>{}</td>", dev, name.replace('<', "&lt;")));
                    for b in bits { out.push_str(if *b { "<td class=y>&#9679;</td>" } else { "<td class=n>&#183;</td>" }); }
                    out.push_str("</tr>");
                }
                out.push_str("</table>");
                fs::write(&path, out).expect("write atlas html");
                eprintln!("wrote {} ({} devices x {} releases)", path, rows.len(), cols.len());
                return;
            }
            if csv {
                print!("device,name");
                for i in &cols { print!(",{}", db.releases[*i].version); }
                println!();
                for (dev, name, bits) in &rows {
                    print!("10DE:{},\"{}\"", dev, name.replace('"', "'"));
                    for b in bits { print!(",{}", if *b { 1 } else { 0 }); }
                    println!();
                }
                return;
            }
            println!("atlas: {} devices x {} {} releases", rows.len(), cols.len(), os);
            println!("{:<12} {:<44} {}", "device", "name", "supported / first / last");
            for (dev, name, _) in rows.iter().take(limit) {
                let c = &db.cards[dev];
                let sup = db.support(c, &os);
                let in_cols = sup.iter().filter(|i| cols.contains(i)).count();
                let first = sup.first().map(|i| db.releases[*i].version.clone()).unwrap_or_default();
                let last = sup.last().map(|i| db.releases[*i].version.clone()).unwrap_or_default();
                println!("{:<12} {:<44} {}/{}  {} .. {}", format!("10DE:{}", dev), if name.len() > 42 { &name[..42] } else { name }, in_cols, cols.len(), first, last);
            }
            if rows.len() > limit { println!("... {} more (use --all, --csv or --html)", rows.len() - limit); }
        }
        _ => {
            println!("nvscope {} - NVIDIA driver support index (Windows + Linux)\n", env!("CARGO_PKG_VERSION"));
            println!("USAGE:");
            println!("  nvscope releases                      list indexed driver releases");
            println!("  nvscope card <name|10DE:xxxx|xxxx>    support across releases");
            println!("  nvscope dropped [linux|windows]       devices that lost support, by release");
            println!("  nvscope compare <old> <new> [os]      devices added/removed between two releases");
            println!("  nvscope next                         what the newest indexed release dropped");
            println!("  nvscope watch [--card ID] [--driver V]  installed vs newest: will an update drop this GPU?");
            println!("  nvscope atlas [--os linux] [--q TEXT] [--csv|--html FILE]  full device x release map");
            println!("  nvscope local                        installed driver on this machine");
            println!("  nvscope vram                         per-process VRAM + throttle reasons (NVML)");
            println!("  nvscope ui [--port 8777]             local web UI");
            println!("  nvscope export --html docs/index.html  static site from the index");
            println!("  nvscope build --linux DIR --windows DIR -o data/nvscope.json");
        }
    }
}

fn local_driver() -> Option<(String, &'static str)> {
    #[cfg(target_os = "linux")]
    {
        if let Ok(s) = fs::read_to_string("/proc/driver/nvidia/version") {
            for tok in s.split_whitespace() {
                if tok.chars().next().map(|c| c.is_ascii_digit()).unwrap_or(false) && tok.contains('.') {
                    return Some((tok.to_string(), "linux"));
                }
            }
        }
    }
    if let Some(v) = nvml::driver_version() {
        return Some((v, if cfg!(windows) { "windows" } else { "linux" }));
    }
    None
}

fn serve(db: &Db, port: u16) {
    let data = serde_json::to_string(&db.to_json()).unwrap();
    let html = SITE.replace("/*__NV_DATA__*/null", &data);
    let listener = std::net::TcpListener::bind(("127.0.0.1", port)).expect("bind");
    println!("nvscope ui on http://127.0.0.1:{}  (Ctrl+C to stop)", port);
    for stream in listener.incoming() {
        let mut s = match stream { Ok(s) => s, Err(_) => continue };
        let mut buf = [0u8; 2048];
        let n = s.read(&mut buf).unwrap_or(0);
        let req = String::from_utf8_lossy(&buf[..n]).to_string();
        let path = req.split_whitespace().nth(1).unwrap_or("/").to_string();
        let (ctype, body) = if path.starts_with("/api/data.json") {
            ("application/json", data.clone())
        } else {
            ("text/html; charset=utf-8", html.clone())
        };
        let resp = format!("HTTP/1.1 200 OK\r\nContent-Type: {}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", ctype, body.as_bytes().len(), body);
        let _ = s.write_all(resp.as_bytes());
    }
}
