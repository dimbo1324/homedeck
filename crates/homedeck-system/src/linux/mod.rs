pub(crate) mod mounts;
pub(crate) mod parse;
pub(crate) mod proc_parse;

#[cfg(target_os = "linux")]
mod actions;
#[cfg(target_os = "linux")]
mod host;
#[cfg(target_os = "linux")]
mod live;

#[cfg(target_os = "linux")]
pub(crate) use actions::{Pinned, is_running, pin};
#[cfg(target_os = "linux")]
pub(crate) use host::{cpu_ticks, host, volumes};
#[cfg(target_os = "linux")]
pub(crate) use live::{processes, sockets};

#[cfg(target_os = "linux")]
pub(crate) fn autostart() -> Result<Vec<crate::autostart::AutostartEntry>, crate::model::SystemError>
{
    use crate::autostart::xdg::{Locations, list};

    let value = |name: &str| std::env::var_os(name);
    list(&Locations::from_environment(
        value("HOME"),
        value("XDG_CONFIG_HOME"),
        value("XDG_CONFIG_DIRS"),
    ))
}

#[cfg(target_os = "linux")]
pub(crate) fn set_autostart_enabled(
    entry: &crate::autostart::AutostartEntry,
    enabled: bool,
) -> Result<(), crate::autostart::AutostartError> {
    use crate::autostart::xdg::Locations;
    use crate::autostart::xdg_toggle::set_enabled;
    use crate::autostart::{AutostartError, ToggleBlock};

    if entry.source != "xdg_autostart" {
        return Err(AutostartError::NotToggleable(ToggleBlock::Unsupported));
    }
    let value = |name: &str| std::env::var_os(name);
    let locations = Locations::from_environment(
        value("HOME"),
        value("XDG_CONFIG_HOME"),
        value("XDG_CONFIG_DIRS"),
    );
    set_enabled(&locations, entry, enabled)
}
