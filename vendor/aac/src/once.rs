//! `std::sync::OnceLock` yerine (KonseyOS uyarlaması).
pub struct OnceLock<T>(spin::Once<T>);

impl<T> OnceLock<T> {
    pub const fn new() -> Self {
        OnceLock(spin::Once::new())
    }
    pub fn get_or_init(&self, f: impl FnOnce() -> T) -> &T {
        self.0.call_once(f)
    }
    pub fn get(&self) -> Option<&T> {
        self.0.get()
    }
}
