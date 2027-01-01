mod mouse;
pub(crate) mod ndi;
mod options;
mod shared;
mod socket;
mod view;
mod wayland;

use anyhow::Result;

pub use self::ndi::available as ndi_available;
pub use self::options::Options;
use crate::launch::Launch;

pub fn run(opts: Options, launch: Launch, runtime: &tokio::runtime::Runtime) -> Result<()> {
    crate::front::set_desktop();
    let _guard = runtime.enter();
    match opts.ndi_source() {
        Some(source) => ndi::run(opts, launch, source),
        None => wayland::run(opts, launch),
    }
}
