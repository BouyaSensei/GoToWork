//! Prints the postings a feed XML yields, then the geographic filter's verdict.
//! Usage: cargo run -p gotowork-core --example rss_check -- <feed.xml> <country> <region>

use gotowork_core::location::{filter_jobs, filter_log_line};
use gotowork_core::sources::parse_rss;
use gotowork_core::types::LocationFilter;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let xml = std::fs::read_to_string(&args[1]).expect("read feed");
    let postings = parse_rss(&xml, "flux");
    for p in &postings {
        println!("[{}] {} | {} | loc={} | desc={}", p.id, p.title, p.company, p.location, p.description);
    }
    if args.len() > 3 {
        let f = LocationFilter {
            country: Some(args[2].clone()),
            region: Some(args[3].clone()),
        };
        let before = postings.len();
        let kept = filter_jobs(postings, &f);
        println!("{}", filter_log_line(&f, kept.len(), before));
        for p in &kept {
            println!("kept: {}", p.title);
        }
    }
}
