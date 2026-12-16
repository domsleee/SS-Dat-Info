use tas_shared::{TasMode, TasSharedMemoryClient};

use crate::replay;

pub fn run(path: &str) -> bool {
    let mut client = match TasSharedMemoryClient::open() {
        Ok(c) => c,
        Err(e) => {
            eprintln!("ERROR: no TAS shared memory ({})", e);
            return false;
        }
    };
    let mode = client.state().mode;
    if mode != TasMode::Off as u32 {
        eprintln!(
            "ERROR: refusing to load while the DLL is in mode {} (REC/PLAY active). Press STOP first.",
            mode
        );
        return false;
    }
    match replay::load_tasrec(std::path::Path::new(path)) {
        Ok(r) => {
            replay::write_to_shared(&mut client, &r);
            println!("loaded {} ticks from {}", r.count, path);
            true
        }
        Err(e) => {
            eprintln!("ERROR: {}", e);
            false
        }
    }
}
