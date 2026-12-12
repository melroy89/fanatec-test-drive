use std::path::PathBuf;

pub(super) fn user_dir(var: &str, fallback: &str) -> Option<PathBuf> {
    std::env::var_os(var)
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(fallback)))
        .map(|p| p.join("fanatec-test-drive"))
}
fn preference(key: &str) -> Option<PathBuf> {
    user_dir("XDG_CONFIG_HOME", ".config").map(|d| d.join(key))
}
pub(super) fn read(key: &str) -> Option<String> {
    std::fs::read_to_string(preference(key)?)
        .ok()
        .map(|value| value.trim().to_owned())
}
pub(super) fn write(key: &str, value: impl std::fmt::Display) -> anyhow::Result<()> {
    let path = preference(key).ok_or_else(|| anyhow::anyhow!("No configuration directory"))?;
    std::fs::create_dir_all(path.parent().unwrap())?;
    let temp = path.with_extension(format!("{}.tmp", std::process::id()));
    std::fs::write(&temp, format!("{value}\n"))?;
    std::fs::rename(temp, path)?;
    Ok(())
}
