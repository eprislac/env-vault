# env-vault

![Alright then, keep your secrets.](assets/mask_keep_your_secrets.png)

A local, encrypted secrets manager for macOS built in Rust. Inspired by HashiCorp Vault, env-vault provides a simple, secure way to store and retrieve sensitive information using industry-standard encryption and your system's secure keychain.

## Features

- **AES-256-GCM Encryption**: Military-grade encryption with authenticated encryption guarantees
- **Keychain Integration**: Master key stored securely in macOS Keychain
- **SQLite Database**: WAL mode for crash-safe operations
- **Interactive TUI**: Beautiful terminal interface (default mode) with Gruvbox theme
- **CLI Interface**: Non-interactive commands for scripting
- **Source Command**: Shell integration for seamless secret access
- **Fresh Key Fetching**: Key retrieved from Keychain on every operation (no stale caching)
- **Startup Notices**: After login, shows available updates and a count of secrets older than 90 days

## Quick Start

### Installation
From crates.io:
```bash
cargo install env-vault
```
From source:
```bash
cargo install --path .
```

On the first normal run, env-vault initializes its database and macOS Keychain.
Secret retrieval is performed directly by the CLI; no background service is
required.
Existing database and Keychain data are migrated automatically on first run.

Cargo does not run cleanup hooks when removing a package. To completely remove
env-vault before uninstalling its binary, run
`env-vault uninstall` and confirm by typing `DELETE`, then run
`cargo uninstall env-vault`. Use `env-vault uninstall --yes` to skip the prompt.
This deletes env-vault's local data and Keychain entries, and removes any
LaunchAgents left by older versions. Manually remove any Env-Vault shell helper
snippets you added to your shell configuration. Reinstalling after cleanup
starts with a new database and Keychain key. Filesystem deletion is not a
guarantee of secure erasure from backups, snapshots, or storage media.

For shell helpers, append the generated script to your shell configuration:

```bash
env-vault source zsh >> ~/.zshrc
```

Use `env-vault source bash >> ~/.bashrc` for Bash, or
`mkdir -p ~/.config/fish/conf.d && env-vault source fish > ~/.config/fish/conf.d/env-vault.fish`
for Fish.
Without an argument, `env-vault source` detects the current shell. `env-vault init`
is also available to initialize the vault without opening the TUI.

### Interactive Mode (Default)

Simply run `env-vault` with no arguments to launch the TUI:

```bash
env-vault
```

This opens an interactive menu with:
- **[0] Get Secret** - Retrieve a stored secret
- **[1] Set Secret** - Create or update a secret
- **[2] List Secrets** - View all stored secrets
- **[3] Delete Secret** - Remove a secret
- **[4] Rotate Secret** - Replace a secret value while keeping its name
- **[5] Setup 2FA** - Enable two-factor authentication
- **[6] Disable 2FA** - Disable two-factor authentication
- **[7] Reset Encryption Key** - Remove the current key; existing secrets become unreadable
- **[8] Exit** - Close env-vault

**Navigation:**
- Use **↑ ↓** arrow keys to select menu items
- Press **ENTER** to execute the selected command
- Press **CTRL+C** to exit
- Press **ESC** to cancel input

### Non-Interactive CLI Mode

For scripting or automation, use direct commands:

```bash
# Store a secret
env-vault set my_api_key "super_secret_password"

# Retrieve a secret
env-vault get my_api_key
# Output: super_secret_password

# List all secrets
env-vault list

# Delete a secret
env-vault delete my_api_key

# Rotate a secret (prompts for the replacement value without echoing it)
env-vault rotate my_api_key
```

## User Interface

The TUI features a polished Gruvbox dark theme with:
- **Numbered menu items** for quick reference
- **Arrow key navigation** for smooth menu selection
- **Real-time input display** with visual feedback
- **Status messages** in the message area (success/error/info)
- **Contextual help** in the footer that changes per mode
- **Visual selection indicator** showing highlighted menu item

```
┌─── 🔐 env-vault                              02:45:23 ────┐
│                                                           │
│  Main Menu                                                │
│  ▶ [0] Get Secret (Retrieve and display a secret)        │
│    [1] Set Secret (Create or update a secret)            │
│    [2] List Secrets (Show all stored secrets)            │
│    [3] Delete Secret (Remove a secret)                    │
│    [4] Rotate Secret (Replace a value under the same name)│
│    [5] Setup 2FA (Enable two-factor authentication)      │
│    [6] Disable 2FA (Disable two-factor authentication)   │
│    [7] Reset Encryption Key                               │
│    [8] Exit (Exit env-vault)                               │
│                                                           │
├───────────────────────────────────────────────────────────┤
│                                                           │
│                                                           │
└───────────────────────────────────────────────────────────┘
```

## Data Storage

### Database
- **Location**: `~/.local/share/env-vault/secrets.db`
- **Format**: SQLite with WAL (Write-Ahead Logging)
- **Features**: Crash-safe, atomic transactions

### Keychain
- **Service**: `env-vault`
- **Username**: `env-vault`
- **Content**: 32-byte encryption key

### Configuration
- **Location**: `~/.local/share/env-vault/tui_config.json`
- **Contains**: TUI preferences and password metadata

## Architecture

### Encryption
```
┌─────────────────────────────────────────┐
│          Plaintext Secret               │
└──────────────┬──────────────────────────┘
               │
               ▼
┌─────────────────────────────────────────┐
│    AES-256-GCM Encryption Engine        │
│  • 32-byte key from Keychain            │
│  • 12-byte random nonce per secret      │
│  • Authenticated encryption (AEAD)      │
└──────────────┬──────────────────────────┘
               │
        ┌──────┴─────────┐
        ▼                ▼
   ┌────────────┐  ┌──────────────┐
   │ Encrypted  │  │ Nonce (IV)   │
   │   Data     │  │ in Database  │
   └────────────┘  └──────────────┘
```

### Database Schema
```sql
CREATE TABLE secrets (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    name TEXT UNIQUE NOT NULL,           -- Secret name/key
    encrypted_data BLOB NOT NULL,        -- AES-256-GCM ciphertext
    iv BLOB NOT NULL,                    -- 12-byte nonce
    tag BLOB NOT NULL,                   -- (reserved for future use)
    created_at DATETIME DEFAULT CURRENT_TIMESTAMP
);
```

### Key Features
- **Fresh Key Fetching**: Every operation fetches the key fresh from Keychain
- **No Caching**: Eliminates risk of stale keys in memory
- **Thread-Safe**: Keychain operations synchronized by macOS

## Commands

### Non-Interactive CLI

| Command | Description | Example |
|---------|-------------|---------|
| `init` | Initialize env-vault database and keychain | `env-vault init` |
| `set` | Store a secret (non-interactive) | `env-vault set api_key "value"` |
| `rotate` | Replace a secret value under the same name (prompts securely) | `env-vault rotate api_key` |
| `get` | Retrieve a secret | `env-vault get api_key` |
| `list` | List all secret names | `env-vault list` |
| `delete` | Remove a secret | `env-vault delete api_key` |
| `reset` | Delete the encryption key; existing secrets become unreadable | `env-vault reset` |
| `uninstall` | Remove env-vault data, Keychain entries, and legacy login services | `env-vault uninstall` |
| `source` | Output shell integration code for the current shell | `env-vault source` |

### Interactive TUI (Default)

Simply run `env-vault` without any command to launch the interactive menu.

## Security Considerations

### Encryption
- **Algorithm**: AES-256-GCM (authenticated encryption)
- **Key Size**: 256 bits (32 bytes)
- **Nonce**: 12 random bytes, unique per secret
- **Authentication**: Built-in with GCM mode
- **Post-quantum**: AES-256 retains roughly 128 bits of brute-force security against Grover's algorithm. This app uses no public-key encryption or key exchange, so a post-quantum KEM is not needed for its local at-rest encryption.

### Key Storage
- **Location**: macOS Keychain (System Credential Storage)
- **Access**: Requires user authentication first time only
- **Availability**: Available to current user via system APIs
- **Protection**: Protected by OS-level security policies

### Reset behavior
`env-vault reset` deletes the Keychain encryption key but leaves the encrypted
database in place. Existing secret values cannot be recovered with a new key.
Run `env-vault init` to create a fresh key for new secrets. The TUI reset action
creates a replacement key immediately; neither reset path re-encrypts existing
records.

### Update Check
At TUI startup, env-vault makes a public request to crates.io for its latest
published version. It sends no secrets; if a newer version is found, a notice
appears after login (including 2FA when enabled). Network failures do not block
the TUI. As with any network request, crates.io receives normal request
metadata such as the IP address and User-Agent. The notice suggests
`cargo install env-vault --force` to update. The same notice also reports the
number of stored secrets older than 90 days.

### Best Practices
1. Initialize env-vault on a secure, encrypted filesystem
2. Regularly audit secrets with `List Secrets`
3. Delete secrets when no longer needed
4. Use `env-vault uninstall` to remove local data and Keychain entries when retiring an installation; `reset` only removes the encryption key.
5. Keep macOS and Rust toolchain up to date

## Development

### Project Structure
```
src/
├── main.rs         -- Entry point and test runner
├── cli.rs          -- Command-line argument parsing
├── commands.rs     -- Command implementations
├── db.rs           -- Database operations (SQLite)
├── encryption.rs   -- AES-256-GCM encryption/decryption
├── keychain.rs     -- macOS Keychain integration
├── tui.rs          -- Terminal UI with number-based menu
├── legacy_service.rs -- Cleanup of LaunchAgents created by older versions
├── utils.rs        -- Utility functions
└── tests.rs        -- Comprehensive test suite
```

### Testing

The project uses TDD (Test-Driven Development) with comprehensive test isolation:

```bash
# Run all tests
cargo test

# Run specific test
cargo test test_database_operations

# Run with output
cargo test -- --nocapture
```

#### Test Coverage
- ✅ Database initialization and operations
- ✅ Encryption/decryption with multiple keys and values
- ✅ Keychain integration
- ✅ CLI parsing
- ✅ Get/set/delete workflows
- ✅ Test database isolation (no cross-test contamination)

#### Test Isolation
Tests use thread-local database path overrides to ensure each test runs in an isolated, temporary database. The `test_database_operations` test verifies exactly 3 secrets are present after insertion.

#### GitHub Actions
The Rust Tests workflow runs `cargo test --locked` on macOS for pushes and pull
requests. The CodeQL workflow analyzes Rust on pushes and pull requests to
`main`, weekly, and by manual dispatch.

### Building

```bash
# Debug build
cargo build

# Release build (optimized)
cargo build --release

# Check without building
cargo check

# Format code
cargo fmt

# Lint code
cargo clippy
```

## Dependencies

### Core
- **clap**: CLI argument parsing with derive macros
- **tokio**: Async runtime
- **sqlx**: Type-safe SQL query builder (SQLite)
- **reqwest**: HTTP client for crates.io release checks

### Encryption & Security
- **aes-gcm**: AES-256-GCM encryption
- **ring**: Cryptographic random number generation
- **keyring**: macOS Keychain access

### UI
- **ratatui**: TUI widget library
- **crossterm**: Terminal manipulation
- **rpassword**: Secure password input

### Utilities
- **chrono**: Date/time handling
- **semver**: Version comparison for release checks
- **serde/serde_json**: Serialization
- **anyhow**: Error handling
- **thiserror**: Error types
- **uuid**: Unique identifiers

### Development
- **tempfile**: Temporary directories for tests

## Troubleshooting

### "no such table: secrets"
Database not initialized. Run `env-vault init` first.

### "Failed to check keychain"
Keychain access denied. Check System Preferences > Security & Privacy.

### "Invalid UTF-8 in plaintext"
Secret contains non-UTF-8 data. Currently env-vault only supports UTF-8 strings.

### "Secret already exists"
Database has UNIQUE constraint on secret names. Delete existing secret first or use a different name.

### TUI doesn't appear/terminal issues
Try:
1. Clear terminal: `clear`
2. Ensure terminal supports 256 colors
3. Check TERM environment variable: `echo $TERM`

## Performance

- **Get Operation**: ~5ms (1 keychain lookup + 1 database query + 1 decryption)
- **Set Operation**: ~10ms (1 keychain lookup + 1 encryption + 1 database insert)
- **List Operation**: ~2ms (1 database query)
- **Database**: SQLite is single-file, suitable for 1000s of secrets

## License

MIT

## Contributing

This project follows TDD principles:

1. Write a failing test
2. Implement the feature to make it pass (GREEN)
3. Refactor for clarity and performance (REFACTOR)

All PRs must:
- Include tests
- Pass `cargo test`
- Pass `cargo clippy`
- Follow `cargo fmt` conventions

## Support

For issues, feature requests, or questions:
- Check the troubleshooting section above
- Review test cases for usage examples
- Inspect database: `sqlite3 ~/.local/share/env-vault/secrets.db`

---

**Made with security and simplicity in mind.** 🔐

## Data Storage

### Database
- **Location**: `~/.local/share/env-vault/secrets.db`
- **Format**: SQLite with WAL (Write-Ahead Logging)
- **Features**: Crash-safe, atomic transactions

### Keychain
- **Service**: `env-vault`
- **Username**: `env-vault`
- **Content**: 32-byte encryption key (hex-encoded)

### Configuration
- **Location**: `~/.local/share/env-vault/tui_config.json`
- **Contains**: TUI preferences and password metadata

## Architecture

### Encryption
```
┌─────────────────────────────────────────┐
│          Plaintext Secret               │
└──────────────┬──────────────────────────┘
               │
               ▼
┌─────────────────────────────────────────┐
│    AES-256-GCM Encryption Engine        │
│  • 32-byte key from Keychain            │
│  • 12-byte random nonce per secret      │
│  • Authenticated encryption (AEAD)      │
└──────────────┬──────────────────────────┘
               │
        ┌──────┴─────────┐
        ▼                ▼
   ┌────────────┐  ┌──────────────┐
   │ Encrypted  │  │ Nonce (IV)   │
   │   Data     │  │ in Database  │
   └────────────┘  └──────────────┘
```

### Database Schema
```sql
CREATE TABLE secrets (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    name TEXT UNIQUE NOT NULL,           -- Secret name/key
    encrypted_data BLOB NOT NULL,        -- AES-256-GCM ciphertext
    iv BLOB NOT NULL,                    -- 12-byte nonce
    tag BLOB NOT NULL,                   -- (reserved for future use)
    created_at DATETIME DEFAULT CURRENT_TIMESTAMP
);
```

### Key Features
- **Fresh Key Fetching**: Every operation (`get`, `set`, `rotate`, `delete`) fetches the key fresh from Keychain
- **No Caching**: Eliminates risk of stale keys in memory
- **Thread-Safe**: Keychain operations synchronized by macOS

## Commands

### Basic Operations

| Command | Description | Example |
|---------|-------------|---------|
| `init` | Initialize env-vault database and keychain | `env-vault init` |
| `set` | Store a secret (interactive or direct) | `env-vault set api_key "value"` |
| `rotate` | Replace a secret value under the same name (prompts securely) | `env-vault rotate api_key` |
| `get` | Retrieve a secret | `env-vault get api_key` |
| `list` | List all secret names | `env-vault list` |
| `delete` | Remove a secret | `env-vault delete api_key` |

### Advanced

| Command | Description |
|---------|-------------|
| `reset` | Delete the encryption key; existing secrets become unreadable |
| `uninstall` | Remove env-vault data, Keychain entries, and legacy login services |
| `source` | Output shell integration code for the current shell |
| `tui` | Launch interactive terminal UI |

## Shell Integration

`env-vault source` prints shell helpers for the detected shell. Append them once
to your shell configuration:

```bash
env-vault source zsh >> ~/.zshrc
```

Use `env-vault source bash >> ~/.bashrc` for Bash, or
`env-vault source fish > ~/.config/fish/conf.d/env-vault.fish` for Fish.

### Using Secrets in Dotfiles and Config Files

The generated shell helper can retrieve a value when needed. For example, add a
wrapper to `~/.zshrc` or `~/.bashrc` that supplies a secret only to the command:

```bash
deploy() {
  DEPLOY_TOKEN="$(env_vault_get deploy_token)" deploy-tool "$@"
}
```

For YAML or TOML, use environment-variable placeholders only when the
application reading the file supports expanding them:

```yaml
# config.yaml
api_token: "${API_TOKEN}"
```

```toml
# config.toml
api_token = "${API_TOKEN}"
```

Launch that application with the value retrieved from env-vault:

```bash
API_TOKEN="$(env-vault get api_token)" app --config config.yaml
```

YAML and TOML do not expand environment variables by themselves. If the
application does not support expansion or environment-based secrets, env-vault
cannot substitute values into its static config automatically. Avoid writing
rendered secrets into tracked or persistent config files.

Then use secrets directly:
```bash
# In shell scripts
export DATABASE_URL=$(env-vault get db_password)
curl -H "Authorization: Bearer $(env-vault get api_token)" https://api.example.com
```

## Security Considerations

### Encryption
- **Algorithm**: AES-256-GCM (authenticated encryption)
- **Key Size**: 256 bits (32 bytes)
- **Nonce**: 12 random bytes, unique per secret
- **Authentication**: Built-in with GCM mode
- **Post-quantum**: AES-256 retains roughly 128 bits of brute-force security against Grover's algorithm. This app uses no public-key encryption or key exchange, so a post-quantum KEM is not needed for its local at-rest encryption.

### Key Storage
- **Location**: macOS Keychain (System Credential Storage)
- **Access**: Requires user authentication first time only
- **Availability**: Available to current user via system APIs
- **Protection**: Protected by OS-level security policies

### Reset behavior
`env-vault reset` deletes the Keychain encryption key but leaves the encrypted
database in place. Existing secret values cannot be recovered with a new key.
Run `env-vault init` to create a fresh key for new secrets. The TUI reset action
creates a replacement key immediately; neither reset path re-encrypts existing
records.

### Update Check
At TUI startup, env-vault makes a public request to crates.io for its latest
published version. It sends no secrets; if a newer version is found, a notice
appears after login (including 2FA when enabled). Network failures do not block
the TUI. As with any network request, crates.io receives normal request
metadata such as the IP address and User-Agent. The notice suggests
`cargo install env-vault --force` to update. The same notice also reports the
number of stored secrets older than 90 days.

### Best Practices
1. Initialize env-vault on a secure, encrypted filesystem
2. Regularly audit secrets with `env-vault list`
3. Delete secrets when no longer needed
4. Use `env-vault uninstall` to remove local data and Keychain entries when retiring an installation; `reset` only removes the encryption key.
5. Keep macOS and Rust toolchain up to date

## Development

### Project Structure
```
src/
├── main.rs         # Entry point and test runner
├── cli.rs          # Command-line argument parsing
├── commands.rs     # Command implementations
├── db.rs           # Database operations (SQLite)
├── encryption.rs   # AES-256-GCM encryption/decryption
├── keychain.rs     # macOS Keychain integration
├── tui.rs          # Terminal UI (ratatui + crossterm)
├── legacy_service.rs # Cleanup of LaunchAgents created by older versions
├── utils.rs        # Utility functions
└── tests.rs        # Comprehensive test suite
```

### Testing

The project uses TDD (Test-Driven Development) with comprehensive test isolation:

```bash
# Run all tests
cargo test

# Run specific test
cargo test test_database_operations

# Run with output
cargo test -- --nocapture
```

#### Test Coverage
- ✅ Database initialization and operations
- ✅ Encryption/decryption with multiple keys and values
- ✅ Keychain integration
- ✅ CLI parsing
- ✅ Get/set/delete workflows
- ✅ Test database isolation (no cross-test contamination)

#### Test Isolation
Tests use thread-local database path overrides to ensure each test runs in an isolated, temporary database. The `test_database_operations` test verifies exactly 3 secrets are present after insertion.

#### GitHub Actions
The Rust Tests workflow runs `cargo test --locked` on macOS for pushes and pull
requests. The CodeQL workflow analyzes Rust on pushes and pull requests to
`main`, weekly, and by manual dispatch.

### Building

```bash
# Debug build
cargo build

# Release build (optimized)
cargo build --release

# Check without building
cargo check

# Format code
cargo fmt

# Lint code
cargo clippy
```

## Dependencies

### Core
- **clap**: CLI argument parsing with derive macros
- **tokio**: Async runtime
- **sqlx**: Type-safe SQL query builder (SQLite)
- **reqwest**: HTTP client for crates.io release checks

### Encryption & Security
- **aes-gcm**: AES-256-GCM encryption
- **ring**: Cryptographic random number generation
- **keyring**: macOS Keychain access

### UI
- **ratatui**: TUI widget library
- **crossterm**: Terminal manipulation

### Utilities
- **chrono**: Date/time handling
- **semver**: Version comparison for release checks
- **serde/serde_json**: Serialization
- **anyhow**: Error handling
- **thiserror**: Error types
- **uuid**: Unique identifiers

### Development
- **tempfile**: Temporary directories for tests

## Roadmap

### Phase 1: Foundation ✅
- [x] Database with SQLite + WAL
- [x] AES-256-GCM encryption
- [x] Keychain integration
- [x] CLI commands (get, set, rotate, delete, list)
- [x] Comprehensive tests

### Phase 2: TUI
- [x] Interactive terminal interface
- [x] Menu for secret management and encryption-key reset
- [x] Gruvbox theme
- [x] Password age warnings

### Phase 3: Advanced
- [x] 2FA support
- [x] Crates.io update notifications
- [x] Secret rotation (replace the value while preserving the name and refreshing its creation date)

## Troubleshooting

### "Failed to check keychain"
Keychain access denied. Check System Preferences > Security & Privacy.

### "Invalid UTF-8 in plaintext"
Secret contains non-UTF-8 data. Currently env-vault only supports UTF-8 strings.

### "Secret already exists"
Database has UNIQUE constraint on secret names. Delete existing secret first or use a different name.

## Performance

- **Get Operation**: ~5ms (1 keychain lookup + 1 database query + 1 decryption)
- **Set Operation**: ~10ms (1 keychain lookup + 1 encryption + 1 database insert)
- **List Operation**: ~2ms (1 database query)
- **Database**: SQLite is single-file, suitable for 1000s of secrets

## License

MIT

## Contributing

This project follows TDD principles:

1. Write a failing test
2. Implement the feature to make it pass (GREEN)
3. Refactor for clarity and performance (REFACTOR)

All PRs must:
- Include tests
- Pass `cargo test`
- Pass `cargo clippy`
- Follow `cargo fmt` conventions

## Support

For issues, feature requests, or questions:
- Check the troubleshooting section above
- Review test cases for usage examples
- Inspect database: `sqlite3 ~/.local/share/env-vault/secrets.db`

---

**Made with security and simplicity in mind.** 🔐
