#![forbid(unsafe_code)]
use std::env;

fn main() {
    let args: Vec<String> = env::args().collect();
    if args.len() < 3 {
        println!("usage: {} <file.mo> [lookup <msgid>|stats|dump]", args[0]);
        return;
    }
    let cat = match gnu_gettext::load(&args[1]) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("error: {e}");
            std::process::exit(1);
        }
    };
    match args[2].as_str() {
        "lookup" if args.len() > 3 => {
            let q = args[3..].join(" ");
            match gnu_gettext::lookup(&cat, &q) {
                Some(v) => println!("{v}"),
                None => println!("(untranslated)"),
            }
        }
        "stats" => {
            let (t, tr, pl) = gnu_gettext::stats(&cat);
            println!(
                "strings={t} translated={tr} plural_entries={pl} coverage={:.0}%",
                if t > 0 {
                    tr as f64 / t as f64 * 100.0
                } else {
                    0.0
                }
            );
        }
        _ => {
            for (k, v) in cat.entries.iter().take(50) {
                println!("{k} => {v}");
            }
            if cat.entries.len() > 50 {
                println!("... {} more", cat.entries.len() - 50);
            }
        }
    }
}
