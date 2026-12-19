use std::{
    error::Error,
    process::{Command, Stdio},
};

fn main() -> Result<(), Box<dyn Error>> {
    let exe = std::env::current_exe()?
        .parent()
        .unwrap()
        .join("composer")
        .with_extension(if cfg!(windows) { "exe" } else { "" });
    let mut cmd = Command::new(&exe)
        .args(std::env::args().skip(1))
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit())
        .stdin(Stdio::inherit())
        .spawn()?;
    let status = cmd.wait()?;
    std::process::exit(status.code().unwrap_or(1));
}
