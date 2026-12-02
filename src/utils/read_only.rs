pub struct ReadOnlyInternal<T>(T);

impl<T> ReadOnlyInternal<T> {
    pub(crate) fn new(value: T) -> Self {
        ReadOnlyInternal(value)
    }
}

impl<T> std::ops::Deref for ReadOnlyInternal<T> {
    type Target = T;
    fn deref(&self) -> &T {
        &self.0
    }
}

pub struct ReadOnly<T>(T);

impl<T> ReadOnly<T> {
    pub fn new(value: T) -> Self {
        ReadOnly(value)
    }
}

impl<T> std::ops::Deref for ReadOnly<T> {
    type Target = T;
    fn deref(&self) -> &T {
        &self.0
    }
}
