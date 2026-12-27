mod builtin;
mod code;
mod computer;
mod edit;
mod filesystem;
mod git;
mod optimal;
mod paths;
mod project;
mod registry;
mod terminal;
mod traits;

#[allow(unused_imports)]
pub use computer::ScreenShot;
#[allow(unused_imports)]
pub use computer::{capture_or_cached, capture_primary, is_gui_tool};
pub use registry::ToolRegistry;
#[allow(unused_imports)]
pub use traits::{PermissionLevel, ToolError, ToolInvoke, ToolSpec};

/// Session boot: hydrate SymbolMap (load SQLite or one-time full index).
pub fn boot_warm_index() -> Result<kloudcode_bench::IndexStats, ToolError> {
    optimal::engine::boot_warm()
}

use registry::ToolRegistry as Registry;

pub fn default_registry() -> Registry {
    let registry = Registry::new();
    builtin::register(&registry);
    filesystem::register(&registry);
    project::register(&registry);
    terminal::register(&registry);
    code::register(&registry);
    edit::register(&registry);
    git::register(&registry);
    computer::register(&registry);
    optimal::register(&registry);
    builtin::register_list_tools(&registry);
    registry
}
