pub fn claim() -> bool {
    true
}
pub fn serve(_on_ask: impl Fn() + Send + 'static) {}
