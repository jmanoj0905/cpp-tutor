//! Stands in for `docker.exe` on a CI machine, where Docker Desktop cannot
//! be: hands everything to the real one, against a Linux Docker inside WSL,
//! and gives that Docker shared folders by the names WSL has for them. That
//! is what Docker Desktop itself does with them.
use std::process::{exit, Command};

fn shared(arg: &str) -> String {
    let b = arg.as_bytes();
    if b.len() > 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && b"\\/".contains(&b[2]) {
        if let Some(end) = arg[2..].find(":/") {
            let path = arg[2..2 + end].replace('\\', "/");
            let drive = arg[..1].to_lowercase();
            return format!("/mnt/{drive}{path}{}", &arg[2 + end..]);
        }
    }
    arg.to_owned()
}

fn main() {
    let args = std::env::args().skip(1).map(|a| shared(&a));
    let done = Command::new(std::env::var("REAL_DOCKER").expect("REAL_DOCKER"))
        .args(["-H", "tcp://127.0.0.1:2375"])
        .args(args)
        .status()
        .expect("the real docker.exe");
    exit(done.code().unwrap_or(1))
}
