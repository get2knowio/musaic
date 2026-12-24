//! The least a program does with the app's store: open, write, read. Built to
//! measure build time and binary size.

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let path = std::env::args()
        .nth(1)
        .ok_or("usage: minimal-sqlite NEW_FILE")?;
    // Opening an older catalog would upgrade it, and only the app copies it first.
    if std::fs::symlink_metadata(&path).is_ok() {
        return Err(format!("refused: {path} exists").into());
    }
    let (db, _) = musaic_db::Db::open_or_create(&path)?;
    musaic_db::settings::set_raw(db.connection(), "minimal", "written")?;
    let read = musaic_db::settings::get_raw(db.connection(), "minimal")?;
    println!("{}", read.unwrap_or_default());
    Ok(())
}
