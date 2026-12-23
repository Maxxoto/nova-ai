#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if nova_shell::mcp::is_mcp_command(&args) {
        std::process::exit(nova_shell::mcp::run_cli(&args[1..]));
    }
    nova_shell::run()
}
