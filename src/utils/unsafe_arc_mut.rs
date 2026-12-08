use std::{
    cell::UnsafeCell,
    ops::{Deref, DerefMut},
    sync::Arc,
};

pub(crate) struct UnsafeArcMut<T>(Arc<Shared<T>>);

struct Shared<T>(UnsafeCell<T>);

// The owner of the handles must coordinate access to the shared value.
unsafe impl<T: Send + Sync> Sync for Shared<T> {}
unsafe impl<T: Send + Sync> Send for Shared<T> {}

impl<T> UnsafeArcMut<T> {
    pub(crate) fn new(value: T) -> Self {
        Self(Arc::new(Shared(UnsafeCell::new(value))))
    }
}

impl<T> Deref for UnsafeArcMut<T> {
    type Target = T;

    fn deref(&self) -> &T {
        unsafe { &*self.0.as_ref().0.get() }
    }
}

impl<T> Clone for UnsafeArcMut<T> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

impl<T> DerefMut for UnsafeArcMut<T> {
    fn deref_mut(&mut self) -> &mut T {
        unsafe { &mut *self.0.as_ref().0.get() }
    }
}
