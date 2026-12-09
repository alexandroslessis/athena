//! `athena-acp.exe`: the agent for an editor (Zed, t3code) over the Agent Client Protocol, on
//! stdin and stdout. A *console* program (editors on Windows cannot drive a GUI program, which
//! has no console), installed beside the app. See `docs/acp/`.

fn main() -> anyhow::Result<()> {
    athena_acp::acp::run()
}
