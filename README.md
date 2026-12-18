# env-vault

![Alright then, keep your secrets.](assets/mask_keep_your_secrets.png)

`env-vault` is a local, encrypted secrets manager for macOS. It stores AES-256-GCM
encrypted values in SQLite and uses the macOS Keychain for the 32-byte encryption
key.

## Install

From crates.io:

```bash
cargo install env-vault
```

From a source checkout:

```bash
cargo install --path .
```

## Quick start

Run without arguments to open the interactive terminal UI:

```bash
env-vault
```

The TUI can create, retrieve, list, rotate, and delete secrets. It also configures
optional TOTP two-factor authentication and can reset the encryption key.

For scripts, retrieve a secret directly:

```bash
env-vault get api_key
env-vault list
```

Initialize the database and Keychain explicitly if needed:

```bash
env-vault init
```

## TUI

The TUI provides:

- Secret lookup and creation
- Secret search and selection
- Secret retrieval
- Secret rotation
- Secret deletion with confirmation
- TOTP setup and disablement
- Encryption-key reset
- Age warnings for secrets older than 90 days
- A crates.io update notice after login

Navigation:

| Key | Action |
|---|---|
| Up/Down | Move through menu items or secrets |
| Enter | Confirm or open the selected item |
| Tab | Move between fields |
| Escape | Cancel and return |
| Ctrl+C | Exit |

When TOTP is enabled, the TUI requires a six-digit code at startup.

## CLI

| Command | Description |
|---|---|
| `env-vault` | Open the TUI |
| `env-vault init` | Initialize the database and Keychain entry |
| `env-vault get <name>` | Print a secret value |
| `env-vault list` | List secret names and creation dates |
| `env-vault source [bash\|zsh\|fish]` | Print shell helpers |
| `env-vault uninstall [--yes]` | Remove vault data and Keychain entries |

Secret mutations are available through the TUI rather than the read-only CLI.

## Shell integration

Generate helpers for the current shell:

```bash
env-vault source zsh >> ~/.zshrc
env-vault source bash >> ~/.bashrc
mkdir -p ~/.config/fish/conf.d
env-vault source fish > ~/.config/fish/conf.d/env-vault.fish
```

The Bash/Zsh helpers are `env_vault_get` and `env_vault_list`. Fish provides
equivalent functions.

Use a secret only for the process that needs it:

```bash
DATABASE_URL="$(env-vault get db_password)" app
curl -H "Authorization: Bearer $(env-vault get api_token)" https://example.com
```

Do not write retrieved values into tracked configuration or source files.

## Data and security

- Database: `~/.local/share/env-vault/secrets.db`
- SQLite journal mode: WAL
- Keychain service and account: `env-vault`
- Keychain content: a random 32-byte AES key
- TOTP secret: stored as a separate macOS Keychain entry
- Configuration: `~/.local/share/env-vault/tui_config.json`

Each secret uses AES-256-GCM with a random 12-byte nonce. The key is fetched
from the Keychain for each operation.

Resetting the encryption key through the TUI deletes the old Keychain key,
creates a replacement key, and leaves the database unchanged. Existing secrets
cannot be decrypted with the replacement key.

At TUI startup, env-vault makes a four-second timeout-bounded request to crates.io
to check for a newer release. It sends no vault secrets. Update notices and the
secret-age count are shown after login. Network or release-check failures do not
stop the TUI.

## Uninstall

On macOS, env-vault can remove its database, Keychain entries, and legacy
LaunchAgents:

```bash
env-vault uninstall
```

This requires typing `DELETE` unless `--yes` is used:

```bash
env-vault uninstall --yes
```

Then remove the binary and any manually added shell helpers:

```bash
cargo uninstall env-vault
```

Uninstall removes application data but cannot guarantee erasure from backups,
snapshots, or storage media.

## Development

```bash
cargo test --locked
cargo check
cargo fmt --check
cargo clippy --all-targets --all-features -- -D warnings
```

The test suite uses thread-local database path overrides so tests do not share
vault data. GitHub Actions runs `cargo test` on macOS and CodeQL analysis on
pushes and pull requests to `main`.

## License

MIT
