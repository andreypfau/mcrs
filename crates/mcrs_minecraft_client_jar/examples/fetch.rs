use mcrs_minecraft_client_jar::{ClientJar, Progress, resolve, vanilla_data};

fn main() {
    let progress = Progress::default();
    match resolve(&progress, |_| false, drop) {
        Ok((_, Some(remainder))) => remainder.finish(),
        Ok((_, None)) => {}
        Err(error) => {
            eprintln!("error: {error}");
            std::process::exit(1);
        }
    }
    match vanilla_data(&ClientJar::InstalledOrDownloaded, None, &progress) {
        Ok(dir) => println!("{}", dir.display()),
        Err(error) => {
            eprintln!("error: {error}");
            std::process::exit(1);
        }
    }
}
