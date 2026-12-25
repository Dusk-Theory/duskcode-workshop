# AI Mail

A local inbox for Dusk Code Desktop on Apple Silicon. One inbox per plugin data directory, shared across chats and projects. It uses no network, system email account or provider credentials.

## Use

Enable AI Mail under Plugins. Open the envelope in the rail. Choose English or Русский in the plugin settings. Search by sender label, subject, body or project with Enter. Open a letter to mark it read. Mark it unread, archive it or restore it from Archive. The open list checks for changes every two seconds.

Ask in chat, “When the build finishes, send one AI Mail letter with the outcome, failures and next step.” A scheduled task with the AI Mail MCP tool enabled can use the same instruction. Normal tool approvals still apply. The plugin does not schedule jobs or forward conversations automatically.

The MCP server exposes only `send_mail`. Required fields are a single-line `source` (80 characters), a single-line `subject` (120), `kind` (result, decision or blocked), and plain-text `body` (3800). The agent supplies the source label. The project label comes from the folder in Dusk's request metadata if available. Neither label verifies identity. Each successful call creates a letter. Check the inbox before retrying an interrupted call.

Letters remain in a local unencrypted SQLite file, `mail.sqlite3`, under Dusk's plugin data directory. Archive keeps the letter. Keep confidential records in their approved store. Send only a short safe summary. The tool has no read operation.

## Development

Run `cargo test --locked -p ai-mail` from the Workshop root. The tests use temporary directories and launch the actual MCP and panel processes. Build with `cargo build --locked --release --target aarch64-apple-darwin -p ai-mail`, then run `scripts/package.sh ai-mail aarch64-apple-darwin`. For a local preview unpack into an empty `~/.config/duskcode/rules/plugins/ai-mail/` directory and enable the plugin in Dusk Code.
