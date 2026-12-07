mod http_context {
    use std::{
        ops::{Deref, DerefMut},
        sync::atomic::{AtomicUsize, Ordering, fence},
    };

    // Private: not visible outside this module
    pub struct HttpContextValue {
        pub value: u8,
    }

    pub struct HttpContext(UnSafeArcMut<HttpContextValue>);

    impl HttpContext {
        pub(crate) fn new(value: u8) -> Self {
            HttpContext(UnSafeArcMut::new(HttpContextValue { value }))
        }
    }
    impl Deref for HttpContext {
        type Target = HttpContextValue;
        fn deref(&self) -> &HttpContextValue {
            &self.0
        }
    }

    impl DerefMut for HttpContext {
        fn deref_mut(&mut self) -> &mut HttpContextValue {
            &mut self.0
        }
    }

    impl Clone for HttpContext {
        fn clone(&self) -> Self {
            HttpContext(self.0.clone())
        }
    }

    // Counter and data live in the same heap allocation
    struct Shared<T> {
        count: AtomicUsize,
        data: T,
    }

    struct UnSafeArcMut<T>(*mut Shared<T>);

    impl<T> UnSafeArcMut<T> {
        fn new(data: T) -> Self {
            let shared = Box::new(Shared { count: AtomicUsize::new(1), data });
            UnSafeArcMut(Box::into_raw(shared))
        }

        fn shared(&self) -> &Shared<T> {
            unsafe { &*self.0 }
        }
    }

    impl<T> Clone for UnSafeArcMut<T> {
        fn clone(&self) -> Self {
            self.shared().count.fetch_add(1, Ordering::Relaxed);
            UnSafeArcMut(self.0)
        }
    }

    impl<T> Drop for UnSafeArcMut<T> {
        fn drop(&mut self) {
            if self.shared().count.fetch_sub(1, Ordering::Release) == 1 {
                // Same pattern as std::sync::Arc
                fence(Ordering::Acquire);
                unsafe { drop(Box::from_raw(self.0)) };
            }
        }
    }

    impl<T> Deref for UnSafeArcMut<T> {
        type Target = T;
        fn deref(&self) -> &T {
            unsafe { &(*self.0).data }
        }
    }

    impl<T> DerefMut for UnSafeArcMut<T> {
        fn deref_mut(&mut self) -> &mut T {
            unsafe { &mut (*self.0).data }
        }
    }
}

use http_context::HttpContext;

fn main() {
    let mut context = HttpContext::new(42);
    println!("HttpContext value: {}", context.value);
    context.value = 7;
    println!("HttpContext value: {}", context.value);
    // context.0 / HttpContextValue: compile error, both are private
}
