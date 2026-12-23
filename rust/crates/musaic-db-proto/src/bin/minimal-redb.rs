//! The least program on the prototype: open, write, read. Its build time and
//! size are compared with `minimal-sqlite`.

use std::path::Path;

use musaic_db_proto::{Db, Options};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let path = std::env::args().nth(1).ok_or("a path is needed")?;
    let db = Db::create(Path::new(&path), &Options::default())?;
    db.set_epoch("minimal")?;
    println!("{}", db.epoch()?);
    Ok(())
}
