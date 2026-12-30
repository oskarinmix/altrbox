//! Contraseñas en el llavero del sistema. Nunca se registran ni se escriben en disco sin cifrar.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use altrbox_core::{AltrboxError, ErrorCode, Result, Secret, ports::SecretStore};

/// Nombre de servicio en el llavero. Coincide con el identificador de Tauri.
const SERVICE: &str = "app.altrbox.desktop";
/// Altrbox was called Grust. Passwords saved under this name move to `SERVICE` when first read.
const OLD_SERVICE: &str = "app.grust.desktop";

/// Llavero nativo, o memoria si el sistema no ofrece uno.
pub struct Keychain {
    persistent: bool,
    native: Option<Arc<dyn NativeStore>>,
    memory: Mutex<HashMap<String, Secret>>,
}

impl Keychain {
    /// Usa el llavero del sistema. Si no está disponible, guarda solo en memoria.
    pub fn new() -> Self {
        Self::with_native(Arc::new(SystemStore))
    }

    /// `true` si las contraseñas sobreviven al cierre de la aplicación.
    pub fn is_persistent(&self) -> bool {
        self.persistent
    }

    fn with_native(native: Arc<dyn NativeStore>) -> Self {
        let persistent = native.available();
        Self {
            persistent,
            native: persistent.then_some(native),
            memory: Mutex::new(HashMap::new()),
        }
    }

    fn memory(&self) -> Result<std::sync::MutexGuard<'_, HashMap<String, Secret>>> {
        self.memory.lock().map_err(|_| internal())
    }
}

impl Default for Keychain {
    fn default() -> Self {
        Self::new()
    }
}

impl SecretStore for Keychain {
    fn set(&self, email: &str, password: &Secret) -> Result<()> {
        if let Some(native) = &self.native {
            native.set(SERVICE, email, password.expose()).map_err(map_native)
        } else {
            self.memory()?.insert(email.to_owned(), password.clone());
            Ok(())
        }
    }

    fn get(&self, email: &str) -> Result<Secret> {
        if let Some(native) = &self.native {
            match native.get(SERVICE, email) {
                Err(NativeError::NotFound) => adopt(native.as_ref(), email),
                found => found,
            }
            .map(Secret::new)
            .map_err(map_native)
        } else {
            self.memory()?.get(email).cloned().ok_or_else(not_found)
        }
    }

    fn delete(&self, email: &str) -> Result<()> {
        if let Some(native) = &self.native {
            for service in [SERVICE, OLD_SERVICE] {
                match native.delete(service, email) {
                    Ok(()) | Err(NativeError::NotFound) => {}
                    Err(error) => return Err(map_native(error)),
                }
            }
            Ok(())
        } else {
            self.memory()?.remove(email);
            Ok(())
        }
    }
}

/// The old entry is only deleted once the new one is saved.
fn adopt(native: &dyn NativeStore, email: &str) -> std::result::Result<String, NativeError> {
    let password = native.get(OLD_SERVICE, email)?;
    if native.set(SERVICE, email, &password).is_ok() {
        let _ = native.delete(OLD_SERVICE, email);
    }
    Ok(password)
}

trait NativeStore: Send + Sync {
    fn available(&self) -> bool;
    fn set(
        &self,
        service: &str,
        user: &str,
        password: &str,
    ) -> std::result::Result<(), NativeError>;
    fn get(&self, service: &str, user: &str) -> std::result::Result<String, NativeError>;
    fn delete(&self, service: &str, user: &str) -> std::result::Result<(), NativeError>;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum NativeError {
    NotFound,
    /// Permiso cancelado, llavero bloqueado u otro fallo de acceso. No es "no existe".
    Unavailable,
    Invalid,
}

struct SystemStore;

impl NativeStore for SystemStore {
    fn available(&self) -> bool {
        keyring::Entry::store_status().is_ok()
    }

    fn set(
        &self,
        service: &str,
        user: &str,
        password: &str,
    ) -> std::result::Result<(), NativeError> {
        entry(service, user)?.set_password(password).map_err(from_keyring)
    }

    fn get(&self, service: &str, user: &str) -> std::result::Result<String, NativeError> {
        entry(service, user)?.get_password().map_err(from_keyring)
    }

    fn delete(&self, service: &str, user: &str) -> std::result::Result<(), NativeError> {
        entry(service, user)?.delete_credential().map_err(from_keyring)
    }
}

fn entry(service: &str, user: &str) -> std::result::Result<keyring::Entry, NativeError> {
    keyring::Entry::new(service, user).map_err(from_keyring)
}

fn from_keyring(error: keyring::Error) -> NativeError {
    match error {
        keyring::Error::NoEntry => NativeError::NotFound,
        keyring::Error::NoStorageAccess(_)
        | keyring::Error::PlatformFailure(_)
        | keyring::Error::NoDefaultStore => NativeError::Unavailable,
        _ => NativeError::Invalid,
    }
}

fn map_native(error: NativeError) -> AltrboxError {
    match error {
        NativeError::NotFound => not_found(),
        NativeError::Unavailable => {
            AltrboxError::new(ErrorCode::SecretsUnavailable, "el llavero no está disponible")
        }
        NativeError::Invalid => internal(),
    }
}

fn not_found() -> AltrboxError {
    AltrboxError::new(ErrorCode::NotFound, "no hay contraseña guardada")
}

fn internal() -> AltrboxError {
    AltrboxError::new(ErrorCode::Internal, "no se pudo usar el almacén de secretos")
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use altrbox_core::{ErrorCode, Secret, ports::SecretStore};

    use super::*;

    const EMAIL: &str = "ana@example.com";
    const PASSWORD: &str = "app-password-secreta";

    #[derive(Default)]
    struct MockNative {
        available: bool,
        deny: bool,
        entries: Mutex<Vec<(String, String, String)>>,
        writes: Mutex<u32>,
    }

    impl MockNative {
        fn ready() -> Arc<Self> {
            Arc::new(Self { available: true, ..Self::default() })
        }

        fn missing() -> Arc<Self> {
            Arc::new(Self { available: false, ..Self::default() })
        }

        fn denying() -> Arc<Self> {
            Arc::new(Self { available: true, deny: true, ..Self::default() })
        }

        fn stored(&self) -> Vec<(String, String, String)> {
            self.entries.lock().unwrap().clone()
        }
    }

    impl NativeStore for MockNative {
        fn available(&self) -> bool {
            self.available
        }

        fn set(
            &self,
            service: &str,
            user: &str,
            password: &str,
        ) -> std::result::Result<(), NativeError> {
            *self.writes.lock().unwrap() += 1;
            if self.deny {
                return Err(NativeError::Unavailable);
            }
            let mut entries = self.entries.lock().unwrap();
            entries.retain(|(s, u, _)| !(s == service && u == user));
            entries.push((service.into(), user.into(), password.into()));
            Ok(())
        }

        fn get(&self, service: &str, user: &str) -> std::result::Result<String, NativeError> {
            if self.deny {
                return Err(NativeError::Unavailable);
            }
            self.entries
                .lock()
                .unwrap()
                .iter()
                .find(|(s, u, _)| s == service && u == user)
                .map(|(_, _, password)| password.clone())
                .ok_or(NativeError::NotFound)
        }

        fn delete(&self, service: &str, user: &str) -> std::result::Result<(), NativeError> {
            if self.deny {
                return Err(NativeError::Unavailable);
            }
            self.entries.lock().unwrap().retain(|(s, u, _)| !(s == service && u == user));
            Ok(())
        }
    }

    fn assert_safe(error: &altrbox_core::AltrboxError) {
        assert!(!error.message.contains(PASSWORD), "el mensaje no debe llevar la contraseña");
        assert!(!error.message.contains(EMAIL), "el mensaje no debe llevar la dirección");
        assert!(!error.message.contains('@'), "el mensaje no debe llevar una dirección");
    }

    #[test]
    fn stores_with_service_and_email() {
        let native = MockNative::ready();
        let keychain = Keychain::with_native(native.clone());
        assert!(keychain.is_persistent());
        keychain.set(EMAIL, &Secret::new(PASSWORD)).unwrap();
        assert_eq!(native.stored(), vec![(SERVICE.into(), EMAIL.into(), PASSWORD.into())]);
        assert_eq!(keychain.get(EMAIL).unwrap().expose(), PASSWORD);
        assert_eq!(SERVICE, "app.altrbox.desktop");
    }

    #[test]
    fn adopts_a_password_saved_under_the_old_name() {
        let native = MockNative::ready();
        native.set(OLD_SERVICE, EMAIL, PASSWORD).unwrap();
        let keychain = Keychain::with_native(native.clone());
        assert_eq!(keychain.get(EMAIL).unwrap().expose(), PASSWORD);
        assert_eq!(native.stored(), vec![(SERVICE.into(), EMAIL.into(), PASSWORD.into())]);

        native.set(OLD_SERVICE, EMAIL, PASSWORD).unwrap();
        keychain.delete(EMAIL).unwrap();
        assert!(native.stored().is_empty());
    }

    #[test]
    fn get_without_save_is_not_found() {
        let keychain = Keychain::with_native(MockNative::ready());
        let error = keychain.get(EMAIL).unwrap_err();
        assert_eq!(error.code, ErrorCode::NotFound);
        assert_safe(&error);
    }

    #[test]
    fn delete_missing_does_not_fail() {
        let keychain = Keychain::with_native(MockNative::ready());
        keychain.delete(EMAIL).unwrap();
        keychain.delete(EMAIL).unwrap();
        keychain.set(EMAIL, &Secret::new(PASSWORD)).unwrap();
        keychain.delete(EMAIL).unwrap();
        keychain.delete(EMAIL).unwrap();
        let error = keychain.get(EMAIL).unwrap_err();
        assert_eq!(error.code, ErrorCode::NotFound);
    }

    #[test]
    fn falls_back_to_memory() {
        let native = MockNative::missing();
        let keychain = Keychain::with_native(native.clone());
        assert!(!keychain.is_persistent());
        keychain.set(EMAIL, &Secret::new(PASSWORD)).unwrap();
        assert_eq!(keychain.get(EMAIL).unwrap().expose(), PASSWORD);
        assert_eq!(*native.writes.lock().unwrap(), 0);
        assert!(native.stored().is_empty());

        let other = Keychain::with_native(MockNative::missing());
        let error = other.get(EMAIL).unwrap_err();
        assert_eq!(error.code, ErrorCode::NotFound);

        keychain.delete(EMAIL).unwrap();
        keychain.delete(EMAIL).unwrap();
        let error = keychain.get(EMAIL).unwrap_err();
        assert_eq!(error.code, ErrorCode::NotFound);
    }

    #[test]
    fn cancelling_permission_is_not_missing() {
        let keychain = Keychain::with_native(MockNative::denying());
        assert!(keychain.is_persistent());

        let set_error = keychain.set(EMAIL, &Secret::new(PASSWORD)).unwrap_err();
        assert_eq!(set_error.code, ErrorCode::SecretsUnavailable);
        assert_safe(&set_error);

        let get_error = keychain.get(EMAIL).unwrap_err();
        assert_eq!(get_error.code, ErrorCode::SecretsUnavailable);
        assert_ne!(get_error.code, ErrorCode::NotFound);
        assert_safe(&get_error);

        let delete_error = keychain.delete(EMAIL).unwrap_err();
        assert_eq!(delete_error.code, ErrorCode::SecretsUnavailable);
        assert_safe(&delete_error);
    }

    /// Usa el llavero real. No se ejecuta en la batería automática.
    #[test]
    #[ignore = "toca el llavero del sistema"]
    fn real_keychain_roundtrip() {
        let keychain = Keychain::new();
        if !keychain.is_persistent() {
            return;
        }
        let email = "altrbox-ignore-test@example.invalid";
        let password = Secret::new("solo-prueba-ignore");
        keychain.delete(email).unwrap();
        keychain.set(email, &password).unwrap();
        assert_eq!(keychain.get(email).unwrap().expose(), password.expose());
        keychain.delete(email).unwrap();
        assert_eq!(keychain.get(email).unwrap_err().code, ErrorCode::NotFound);
    }
}
