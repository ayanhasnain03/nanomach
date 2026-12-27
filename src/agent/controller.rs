#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VisionAttach {

    None,

    FromScreenshot,

    AfterNavigation,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolDomain {
    Code,
    Computer,
    Git,
    Shell,
    Meta,
}

pub fn vision_attach_for(tool_names: &[String]) -> VisionAttach {
    let mut saw_screenshot = false;
    let mut saw_nav = false;
    for name in tool_names {
        match name.as_str() {
            "screenshot" => saw_screenshot = true,
            "open_url" => saw_nav = true,
            _ => {}
        }
    }
    if saw_screenshot {
        VisionAttach::FromScreenshot
    } else if saw_nav {
        VisionAttach::AfterNavigation
    } else {
        VisionAttach::None
    }
}

pub fn tool_domain(name: &str) -> ToolDomain {
    match name {
        "read_file"
        | "write_file"
        | "list_dir"
        | "mkdir"
        | "code_outline"
        | "code_symbols"
        | "code_search"
        | "project_overview"
        | "prepare_context"
        | "workspace_index"
        | "str_replace"
        | "insert_lines"
        | "delete_lines" => ToolDomain::Code,
        "git_status" | "git_diff" | "git_log" | "git_commit" => ToolDomain::Git,
        "run_command" => ToolDomain::Shell,
        "move_mouse"
        | "mouse_click"
        | "mouse_scroll"
        | "mouse_position"
        | "type_text"
        | "key_press"
        | "wait"
        | "screenshot"
        | "open_url"
        | "list_windows" => ToolDomain::Computer,
        _ => ToolDomain::Meta,
    }
}

pub fn is_local_input_tool(name: &str) -> bool {
    matches!(
        name,
        "move_mouse"
            | "mouse_click"
            | "mouse_scroll"
            | "mouse_position"
            | "type_text"
            | "key_press"
            | "wait"
            | "list_windows"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_input_skips_vision() {
        let names = vec![
            "move_mouse".into(),
            "type_text".into(),
            "key_press".into(),
            "wait".into(),
        ];
        assert_eq!(vision_attach_for(&names), VisionAttach::None);
        assert!(is_local_input_tool("move_mouse"));
    }

    #[test]
    fn screenshot_requests_vision() {
        assert_eq!(
            vision_attach_for(&["screenshot".into()]),
            VisionAttach::FromScreenshot
        );
    }

    #[test]
    fn open_url_requests_nav_vision() {
        assert_eq!(
            vision_attach_for(&["open_url".into()]),
            VisionAttach::AfterNavigation
        );
    }

    #[test]
    fn code_tools_skip_vision() {
        assert_eq!(
            vision_attach_for(&["str_replace".into(), "read_file".into()]),
            VisionAttach::None
        );
    }

    #[test]
    fn domains() {
        assert_eq!(tool_domain("str_replace"), ToolDomain::Code);
        assert_eq!(tool_domain("move_mouse"), ToolDomain::Computer);
        assert_eq!(tool_domain("git_status"), ToolDomain::Git);
    }
}
