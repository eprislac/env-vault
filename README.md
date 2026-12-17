# env-vault

![Alright then, keep your secrets.](assets/mask_keep_your_secrets.png)

A local, encrypted secrets manager for macOS built in Rust. Inspired by HashiCorp Vault, env-vault provides a simple, secure way to store and retrieve sensitive information using industry-standard encryption and your system's secure keychain.

## Features

- **AES-256-GCM Encryption**: Military-grade encryption with authenticated encryption guarantees
- **Keychain Integration**: Master key stored securely in macOS Keychain
- **SQLite Database**: WAL mode for crash-safe operations
- **Interactive TUI**: Beautiful terminal interface (default mode) with Gruvbox theme
- **CLI Interface**: Non-interactive commands for scripting
- **Service Mode**: HTTP API server on port 54321, managed at login by macOS LaunchAgent
- **Source Command**: Shell integration for seamless secret access
- **Fresh Key Fetching**: Key retrieved from Keychain on every operation (no stale caching)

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

On the first normal run, env-vault initializes the database and macOS Keychain,
installs its LaunchAgent, and starts the HTTP service automatically. You do not
need to run `env-vault install` after installing the binary. The service starts
at login, and launchd stops it at logout or restart. `env-vault install` remains
available to explicitly reinstall the service.
Existing database and Keychain data are migrated automatically on first run.

Cargo does not run cleanup hooks when removing a package. To completely remove
env-vault before uninstalling its binary, run
`env-vault uninstall` and confirm by typing `DELETE`, then run
`cargo uninstall env-vault`. Use `env-vault uninstall --yes` to skip the prompt.
This deletes env-vault's local data, LaunchAgents, and current and legacy
Keychain entries. Manually remove any Env-Vault shell helper snippets you added
to your shell configuration. Reinstalling after cleanup starts with a new
database and Keychain key. Filesystem deletion is not a guarantee of secure
erasure from backups, snapshots, or storage media.

For shell helpers, append the generated script to your shell configuration:

```bash
env-vault source zsh >> ~/.zshrc
```

Use `env-vault source bash >> ~/.bashrc` for Bash, or
`mkdir -p ~/.config/fish/conf.d && env-vault source fish > ~/.config/fish/conf.d/env-vault.fish`
for Fish.
Without an argument, `env-vault source` detects the current shell. `env-vault init`
remains available to initialize env-vault without installing the login service.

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
- **[4] Setup 2FA** - Enable two-factor authentication
- **[5] Disable 2FA** - Disable two-factor authentication
- **[6] Reset Encryption Key** - Remove the current key; existing secrets become unreadable
- **[7] Exit** - Close env-vault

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
│    [4] Setup 2FA (Enable two-factor authentication)      │
│    [5] Disable 2FA (Disable two-factor authentication)   │
│    [6] Reset Encryption Key                               │
│    [7] Exit (Exit env-vault)                               │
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
| `install` | Manually initialize/reinstall its macOS login service (normally automatic on first use) | `env-vault install` |
| `init` | Initialize env-vault database and keychain | `env-vault init` |
| `set` | Store a secret (non-interactive) | `env-vault set api_key "value"` |
| `get` | Retrieve a secret | `env-vault get api_key` |
| `list` | List all secret names | `env-vault list` |
| `delete` | Remove a secret | `env-vault delete api_key` |
| `reset` | Delete the encryption key; existing secrets become unreadable | `env-vault reset` |
| `uninstall` | Remove env-vault data, Keychain entries, and login services | `env-vault uninstall` |
| `source` | Output shell integration code for the current shell | `env-vault source` |
| `service` | Manage HTTP API server | `env-vault service start` |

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
├── service.rs      -- HTTP API server and LaunchAgent management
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
- [x] CLI commands (get, set, delete, list)
- [x] Comprehensive tests

### Phase 2: TUI ✅
- [x] Interactive terminal interface
- [x] Number-based menu items (0-5)
- [x] Arrow key navigation
- [x] Enter to execute
- [x] Gruvbox theme
- [ ] Password age warnings
- [ ] Multi-select operations

### Phase 3: Service/API
- [ ] HTTP server on port 54321
- [ ] `/get`, `/set`, `/list`, `/delete`, `/healthz` endpoints
- [ ] Token-based authentication
- [ ] Request/response logging

### Phase 4: Advanced
- [ ] 2FA support
- [ ] Secret rotation policies
- [ ] Audit logging
- [ ] Backup/restore functionality
- [ ] Multi-user support
- [ ] Secret expiration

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
- **Fresh Key Fetching**: Every operation (`get`, `set`, `delete`) fetches the key fresh from Keychain
- **No Caching**: Eliminates risk of stale keys in memory
- **Thread-Safe**: Keychain operations synchronized by macOS

## Commands

### Basic Operations

| Command | Description | Example |
|---------|-------------|---------|
| `install` | Manually initialize/reinstall its macOS login service (normally automatic on first use) | `env-vault install` |
| `init` | Initialize env-vault database and keychain | `env-vault init` |
| `set` | Store a secret (interactive or direct) | `env-vault set api_key "value"` |
| `get` | Retrieve a secret | `env-vault get api_key` |
| `list` | List all secret names | `env-vault list` |
| `delete` | Remove a secret | `env-vault delete api_key` |

### Advanced

| Command | Description |
|---------|-------------|
| `reset` | Delete the encryption key; existing secrets become unreadable |
| `uninstall` | Remove env-vault data, Keychain entries, and login services |
| `source` | Output shell integration code for the current shell |
| `tui` | Launch interactive terminal UI |
| `service start` | Start HTTP API server |
| `service stop` | Stop API server |
| `service status` | Check server status |

## Shell Integration

`env-vault source` prints shell helpers for the detected shell. Append them once
to your shell configuration:

```bash
env-vault source zsh >> ~/.zshrc
```

Use `env-vault source bash >> ~/.bashrc` for Bash, or
`env-vault source fish > ~/.config/fish/conf.d/env-vault.fish` for Fish.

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
├── service.rs      # HTTP API server and LaunchAgent management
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

### Encryption & Security
- **aes-gcm**: AES-256-GCM encryption
- **ring**: Cryptographic random number generation
- **keyring**: macOS Keychain access

### UI
- **ratatui**: TUI widget library
- **crossterm**: Terminal manipulation

### Utilities
- **chrono**: Date/time handling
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
- [x] CLI commands (get, set, delete, list)
- [x] Comprehensive tests

### Phase 2: TUI
- [x] Interactive terminal interface
- [x] Menu system (get, set, delete, forgot, change, 2FA, quit)
- [x] Gruvbox theme
- [ ] Password age warnings
- [ ] Multi-select operations

### Phase 3: Service/API
- [ ] HTTP server on port 54321
- [ ] `/get`, `/set`, `/list`, `/delete`, `/healthz` endpoints
- [ ] Token-based authentication
- [ ] Request/response logging

### Phase 4: Advanced
- [ ] 2FA support
- [ ] Secret rotation policies
- [ ] Audit logging
- [ ] Backup/restore functionality
- [ ] Multi-user support
- [ ] Secret expiration

## Troubleshooting

### "no such table: secrets"
Database not initialized. Run `env-vault init` first.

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
