use std::{env, error::Error, fs, io::Write, path::Path};

use flate2::{Compression, write::GzEncoder};

const ASSETS: [&str; 4] = ["index.html", "app.css", "app.js", "logo.svg"];

fn main() -> Result<(), Box<dyn Error>> {
    for name in ASSETS {
        println!("cargo:rerun-if-changed=web/{name}");
    }
    if env::var("CARGO_CFG_TARGET_OS")? != "espidf" {
        return Ok(());
    }
    embuild::build::CfgArgs::output_propagated("ESP_IDF")?;
    embuild::build::LinkArgs::output_propagated("ESP_IDF")?;
    let out = env::var("OUT_DIR")?;
    for name in ASSETS {
        let file = fs::File::create(Path::new(&out).join(name).with_added_extension("gz"))?;
        let mut gzip = GzEncoder::new(file, Compression::best());
        gzip.write_all(&fs::read(Path::new("web").join(name))?)?;
        gzip.finish()?;
    }
    Ok(())
}
