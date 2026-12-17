//! Tests for env-vault

use tempfile::tempdir;

#[test]
fn uninstall_skips_legacy_data_migration() {
    use crate::cli::{Cli, Commands};
    assert!(!crate::should_migrate_legacy_data(&Cli {
        command: Some(Commands::Uninstall { yes: false })
    }));
    assert!(crate::should_migrate_legacy_data(&Cli {
        command: Some(Commands::Init)
    }));
}

/// Test that init creates the data directory and initializes database
#[tokio::test]
async fn test_init_creates_data_directory_and_db() {
    let temp_dir = tempdir().unwrap();
    let data_dir = temp_dir.path().join("env-vault-test");

    // Set test database override to use temp directory
    let db_path = data_dir.join("secrets.db");
    crate::db::set_test_db_path(Some(db_path.clone()));

    // Create data directory first
    std::fs::create_dir_all(&data_dir).unwrap();

    // Initialize
    crate::db::ensure_db_initialized().await.unwrap();

    // Verify database exists
    assert!(db_path.exists(), "Database should be created");

    // Clean up
    crate::db::set_test_db_path(None);
}

/// Test get/set command flow - uses mock key
#[tokio::test]
async fn test_get_set_flow() {
    let temp_dir = tempdir().unwrap();
    let db_path = temp_dir.path().join("test_getset.db");

    // Set test database override
    crate::db::set_test_db_path(Some(db_path.clone()));

    // Initialize schema
    if let Some(parent) = db_path.parent() {
        std::fs::create_dir_all(parent).unwrap();
    }
    crate::db::ensure_db_initialized().await.unwrap();

    // Use a mock key
    let key = crate::encryption::generate_key();

    // Set a secret
    let name = "test_secret";
    let value = "my_secret_password";
    let (encrypted_data, iv, tag) = crate::encryption::encrypt(value.as_bytes(), &key).unwrap();

    crate::db::insert_secret(name, &encrypted_data, &iv, &tag)
        .await
        .unwrap();

    // Get the secret back
    let retrieved = crate::db::get_secret(name).await.unwrap();
    assert!(retrieved.is_some(), "Secret should be retrievable");

    let (enc_data, enc_iv, enc_tag, _) = retrieved.unwrap();
    let decrypted = crate::encryption::decrypt(&enc_data, &enc_iv, &enc_tag, &key).unwrap();

    assert_eq!(decrypted, value, "Decrypted value should match original");

    // Clean up
    crate::db::set_test_db_path(None);
}

/// Test encryption/decryption with different keys and values
#[tokio::test]
async fn test_encryption_decryption() {
    // Generate two different keys
    let key1 = crate::encryption::generate_key();
    let key2 = crate::encryption::generate_key();

    // Test different values
    let test_values = vec![
        "simple_password",
        "password with spaces",
        "password_with_special_chars!@#$%",
        "password with unicode: ñandú 日本語",
        "", // empty string
    ];

    for value in test_values {
        let (encrypted, nonce, _) = crate::encryption::encrypt(value.as_bytes(), &key1).unwrap();
        let decrypted = crate::encryption::decrypt(&encrypted, &nonce, &[], &key1).unwrap();
        assert_eq!(
            decrypted, value,
            "Decryption should match for value: {}",
            value
        );

        // Verify decryption with wrong key fails
        let result = crate::encryption::decrypt(&encrypted, &nonce, &[], &key2);
        assert!(result.is_err(), "Decryption with wrong key should fail");
    }
}

/// Test keychain operations with custom service name
#[tokio::test]
async fn test_keychain_operations() {
    let service_name = "env-vault-test-keychain-unique";
    let username = "test-user";

    // Clean up any existing credentials
    if let Ok(entry) = keyring::Entry::new(service_name, username) {
        let _ = entry.delete_credential();
    }

    // Set a key in keychain
    let test_key = crate::encryption::generate_key();
    let entry = keyring::Entry::new(service_name, username).unwrap();
    entry
        .set_password(&String::from_utf8_lossy(&test_key))
        .unwrap();

    // Retrieve the key
    let retrieved = entry.get_password().unwrap();
    assert_eq!(retrieved, String::from_utf8_lossy(&test_key));

    // Clean up
    let _ = entry.delete_credential();
}

/// Test CLI help command
#[test]
fn test_cli_help() {
    use crate::cli::Cli;
    use clap::Parser;

    // Test that --version works
    let result = Cli::try_parse_from(["env-vault", "--version"]);
    assert!(result.is_err(), "Version should exit");
}

#[test]
fn removed_service_commands_are_not_available_from_the_cli() {
    use crate::cli::Cli;
    use clap::Parser;

    for args in [
        vec!["env-vault", "service", "token"],
        vec!["env-vault", "service", "status"],
        vec!["env-vault", "install"],
    ] {
        assert!(Cli::try_parse_from(args).is_err());
    }
}

#[test]
fn secret_mutation_commands_are_not_available_from_the_cli() {
    use crate::cli::Cli;
    use clap::Parser;

    for args in [
        vec!["env-vault", "set", "api_key", "value"],
        vec!["env-vault", "rotate", "api_key"],
        vec!["env-vault", "delete", "api_key"],
        vec!["env-vault", "reset"],
    ] {
        assert!(Cli::try_parse_from(args).is_err());
    }
}

#[tokio::test]
async fn rotate_secret_replaces_value_and_resets_creation_date() {
    let temp_dir = tempdir().unwrap();
    let db_path = temp_dir.path().join("test_rotate.db");
    crate::db::set_test_db_path(Some(db_path.clone()));
    crate::db::ensure_db_initialized().await.unwrap();

    let key = crate::encryption::generate_key();
    let (old_data, old_iv, old_tag) = crate::encryption::encrypt(b"old value", &key).unwrap();
    crate::db::insert_secret("api_key", &old_data, &old_iv, &old_tag)
        .await
        .unwrap();

    let pool = crate::db::init_pool(&db_path).await.unwrap();
    sqlx::query("UPDATE secrets SET created_at = '2000-01-01 00:00:00' WHERE name = ?")
        .bind("api_key")
        .execute(&pool)
        .await
        .unwrap();

    let (new_data, new_iv, new_tag) = crate::encryption::encrypt(b"new value", &key).unwrap();
    assert!(
        crate::db::rotate_secret("api_key", &new_data, &new_iv, &new_tag)
            .await
            .unwrap()
    );

    let (encrypted, iv, tag, created_at) = crate::db::get_secret("api_key").await.unwrap().unwrap();
    assert_eq!(
        crate::encryption::decrypt(&encrypted, &iv, &tag, &key).unwrap(),
        "new value"
    );
    assert!(created_at.timestamp() > 946_684_800);
    assert_eq!(crate::db::list_secrets().await.unwrap().len(), 1);
    crate::db::set_test_db_path(None);
}

#[tokio::test]
async fn rotate_secret_missing_name_and_failed_insert_preserve_existing_secret() {
    let temp_dir = tempdir().unwrap();
    let db_path = temp_dir.path().join("test_rotate_rollback.db");
    crate::db::set_test_db_path(Some(db_path.clone()));
    crate::db::ensure_db_initialized().await.unwrap();

    let (old_data, old_iv, old_tag) = (
        b"old encrypted".as_slice(),
        b"old iv".as_slice(),
        b"old tag".as_slice(),
    );
    crate::db::insert_secret("api_key", old_data, old_iv, old_tag)
        .await
        .unwrap();
    assert!(!crate::db::rotate_secret("missing", b"new", b"iv", b"tag")
        .await
        .unwrap());

    let pool = crate::db::init_pool(&db_path).await.unwrap();
    sqlx::query(
        "CREATE TRIGGER reject_secret_insert BEFORE INSERT ON secrets BEGIN SELECT RAISE(ABORT, 'forced insert failure'); END",
    )
    .execute(&pool)
    .await
    .unwrap();
    assert!(crate::db::rotate_secret("api_key", b"new", b"iv", b"tag")
        .await
        .is_err());

    let (data, iv, tag, _) = crate::db::get_secret("api_key").await.unwrap().unwrap();
    assert_eq!(data, old_data);
    assert_eq!(iv, old_iv);
    assert_eq!(tag, old_tag);
    crate::db::set_test_db_path(None);
}

/// Test database operations with isolated database
#[tokio::test]
async fn test_database_operations() {
    // Use a unique temp directory for this test
    let temp_dir = tempdir().unwrap();
    let db_path = temp_dir.path().join("test_db_operations.db");

    // Set test database override
    crate::db::set_test_db_path(Some(db_path.clone()));

    // Create parent directory
    if let Some(parent) = db_path.parent() {
        std::fs::create_dir_all(parent).unwrap();
    }

    // Initialize fresh database
    crate::db::ensure_db_initialized().await.unwrap();

    // Use a mock key
    let _key = crate::encryption::generate_key();

    // Test insert
    crate::db::insert_secret("test1", b"encrypted1", b"iv1", b"tag1")
        .await
        .unwrap();
    crate::db::insert_secret("test2", b"encrypted2", b"iv2", b"tag2")
        .await
        .unwrap();
    crate::db::insert_secret("test3", b"encrypted3", b"iv3", b"tag3")
        .await
        .unwrap();

    // Test get existing
    let secret = crate::db::get_secret("test1").await.unwrap();
    assert!(secret.is_some());

    // Test get non-existing
    let secret = crate::db::get_secret("nonexistent").await.unwrap();
    assert!(secret.is_none());

    // Test list - should have exactly 3 secrets
    let secrets = crate::db::list_secrets().await.unwrap();
    assert_eq!(
        secrets.len(),
        3,
        "Should have 3 secrets, found: {}",
        secrets.len()
    );

    // Test delete
    let deleted = crate::db::delete_secret("test2").await.unwrap();
    assert!(deleted, "Should have deleted test2");

    let secrets = crate::db::list_secrets().await.unwrap();
    assert_eq!(
        secrets.len(),
        2,
        "Should have 2 secrets after delete, found: {}",
        secrets.len()
    );

    // Clean up
    crate::db::set_test_db_path(None);
}

/// Test password input flow - uses keyring directly
#[test]
fn test_password_input_flow() {
    // Test that keyring works for basic operations
    let service_name = "env-vault-test-pwflow";
    let username = "test";

    // Clean up first - delete if exists
    let _ = keyring::Entry::new(service_name, username).map(|e| e.delete_credential());

    // Set a key
    let test_key = crate::encryption::generate_key();
    let entry = keyring::Entry::new(service_name, username).unwrap();
    entry
        .set_password(&String::from_utf8_lossy(&test_key))
        .unwrap();

    // Get the key
    let retrieved = entry.get_password().unwrap();
    assert_eq!(retrieved, String::from_utf8_lossy(&test_key));

    // Test that we can get it again (using new entry)
    let entry2 = keyring::Entry::new(service_name, username).unwrap();
    let key = entry2.get_password().unwrap();
    assert_eq!(key, String::from_utf8_lossy(&test_key));

    // Clean up
    let _ = entry2.delete_credential();
}
