use gotowork_core::manual::civil_from_days;

fn main() {
    let epoch: u64 = 1_764_547_200_000;
    let secs = epoch / 1000;
    let days = secs / 86_400;
    let rem = secs % 86_400;
    println!("secs={secs} days={days} rem={rem} hh={} mm={}", rem / 3600, (rem % 3600) / 60);
    println!("civil={:?}", civil_from_days(days as i64));
    println!("civil(zero)={:?}", civil_from_days(0));
}
