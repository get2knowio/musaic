//! The least a program does with the app's store: open, write, read. Built to
//! measure build time and binary size, against its redb counterpart.

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let path = std::env::args()
        .nth(1)
        .ok_or("usage: minimal-sqlite FILE")?;
    let (db, _) = musaic_db::Db::open_or_create(&path)?;
    musaic_db::settings::set_raw(db.connection(), "minimal", "written")?;
    let read = musaic_db::settings::get_raw(db.connection(), "minimal")?;
    println!("{}", read.unwrap_or_default());
    Ok(())
}
