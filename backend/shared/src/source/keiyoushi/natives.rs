//! Java and Kotlin library methods that dexvm does not provide, added
//! through its process-wide native registry. Without them an extension
//! that calls one stops with a resolution error.

use std::sync::Once;

use dexvm::vm::error::JvmError;
use dexvm::vm::object::{JsonVal, Native};
use dexvm::vm::{NatErr, NativeEntry};
use dexvm::{JValue, Vm};

/// Registers the methods below once per process, before the first VM is
/// created (dexvm installs them into every VM created afterwards).
pub fn register() {
    static REGISTER: Once = Once::new();
    REGISTER.call_once(|| dexvm::vm::native::register_global(TABLE));
}

const TABLE: &[NativeEntry] = &[
    // dexvm's CookieManager stores nothing: `setCookie` is dropped and
    // `getCookie` returns null. Extensions set cookies through it (e.g.
    // keiyoushi's `addCookie` for an age or language gate) and read the
    // cookies of a solved check from it. It is backed by rakuyomi's cookie
    // store, which every request of rakuyomi and the extensions uses.
    NativeEntry {
        class: "Landroid/webkit/CookieManager;",
        name: "setCookie",
        sig: "(Ljava/lang/String;Ljava/lang/String;)V",
        instance: true,
        f: cookie_manager_set_cookie,
    },
    NativeEntry {
        class: "Landroid/webkit/CookieManager;",
        name: "getCookie",
        sig: "(Ljava/lang/String;)Ljava/lang/String;",
        instance: true,
        f: cookie_manager_get_cookie,
    },
    // The store always accepts cookies.
    NativeEntry {
        class: "Landroid/webkit/CookieManager;",
        name: "setAcceptCookie",
        sig: "(Z)V",
        instance: true,
        f: cookie_manager_accept,
    },
    NativeEntry {
        class: "Landroid/webkit/CookieManager;",
        name: "setAcceptThirdPartyCookies",
        sig: "(Landroid/webkit/WebView;Z)V",
        instance: true,
        f: cookie_manager_accept,
    },
    NativeEntry {
        class: "Ljava/time/format/DateTimeFormatter;",
        name: "withZone",
        sig: "(Ljava/time/ZoneId;)Ljava/time/format/DateTimeFormatter;",
        instance: true,
        f: formatter_with_zone,
    },
    NativeEntry {
        class: "Ljava/time/format/DateTimeFormatterBuilder;",
        name: "parseCaseInsensitive",
        sig: "()Ljava/time/format/DateTimeFormatterBuilder;",
        instance: true,
        f: builder_parse_case_insensitive,
    },
    NativeEntry {
        class: "Ljava/lang/Character;",
        name: "toTitleCase",
        sig: "(C)C",
        instance: false,
        f: character_to_title_case,
    },
    NativeEntry {
        class: "Lkotlin/ranges/IntProgression;",
        name: "iterator",
        sig: "()Ljava/util/Iterator;",
        instance: true,
        f: int_progression_iterator,
    },
    // dexvm's IntIterator only counts up by one (an IntRange cursor);
    // these also walk the progression cursor of `IntProgression.iterator`.
    NativeEntry {
        class: "Lkotlin/collections/IntIterator;",
        name: "hasNext",
        sig: "()Z",
        instance: true,
        f: int_iterator_has_next,
    },
    NativeEntry {
        class: "Lkotlin/collections/IntIterator;",
        name: "nextInt",
        sig: "()I",
        instance: true,
        f: int_iterator_next_int,
    },
    NativeEntry {
        class: "Lkotlin/collections/IntIterator;",
        name: "next",
        sig: "()Ljava/lang/Object;",
        instance: true,
        f: int_iterator_next,
    },
    // dexvm gives `new Buffer()` no byte store, so the first read or
    // write of an empty buffer throws a NullPointerException.
    NativeEntry {
        class: "Lokio/Buffer;",
        name: "<init>",
        sig: "()V",
        instance: true,
        f: okio_buffer_init,
    },
    // dexvm registers `escape` as an instance method of the companion but
    // reads the receiver as the text, which throws a NullPointerException.
    NativeEntry {
        class: "Lkotlin/text/Regex$Companion;",
        name: "escape",
        sig: "(Ljava/lang/String;)Ljava/lang/String;",
        instance: true,
        f: regex_companion_escape,
    },
    // kotlinx.coroutines declares the Mutex methods with an `owner`
    // parameter; dexvm only provides them without it.
    NativeEntry {
        class: "Lkotlinx/coroutines/sync/Mutex;",
        name: "lock",
        sig: "(Ljava/lang/Object;Lkotlin/coroutines/Continuation;)Ljava/lang/Object;",
        instance: true,
        f: mutex_lock_with_owner,
    },
    NativeEntry {
        class: "Lkotlinx/coroutines/sync/Mutex;",
        name: "tryLock",
        sig: "(Ljava/lang/Object;)Z",
        instance: true,
        f: mutex_try_lock_with_owner,
    },
    NativeEntry {
        class: "Lkotlinx/coroutines/sync/Mutex;",
        name: "unlock",
        sig: "(Ljava/lang/Object;)V",
        instance: true,
        f: mutex_unlock_with_owner,
    },
    // dexvm's `async` drops an exception thrown by the block and its
    // `await` then returns null. As in kotlinx.coroutines, the exception is
    // kept in the Deferred and thrown again by `await`/`awaitAll`.
    NativeEntry {
        class: "Lkotlinx/coroutines/BuildersKt;",
        name: "async$default",
        sig: "(Lkotlinx/coroutines/CoroutineScope;Lkotlin/coroutines/CoroutineContext;Lkotlinx/coroutines/CoroutineStart;Lkotlin/jvm/functions/Function2;ILjava/lang/Object;)Lkotlinx/coroutines/Deferred;",
        instance: false,
        f: async_default,
    },
    NativeEntry {
        class: "Lkotlinx/coroutines/Deferred;",
        name: "await",
        sig: "(Lkotlin/coroutines/Continuation;)Ljava/lang/Object;",
        instance: true,
        f: deferred_await,
    },
    NativeEntry {
        class: "Lkotlinx/coroutines/AwaitKt;",
        name: "awaitAll",
        sig: "(Ljava/util/Collection;Lkotlin/coroutines/Continuation;)Ljava/lang/Object;",
        instance: false,
        f: await_all_collection,
    },
    // `awaitAll(vararg deferreds)`; dexvm only provides the Collection form.
    NativeEntry {
        class: "Lkotlinx/coroutines/AwaitKt;",
        name: "awaitAll",
        sig: "([Lkotlinx/coroutines/Deferred;Lkotlin/coroutines/Continuation;)Ljava/lang/Object;",
        instance: false,
        f: await_all_array,
    },
    // dexvm represents `KType` and `KClass` by the `java.lang.Class` itself
    // (`Reflection.typeOf` returns its argument), so `KType.getClassifier()`
    // is called on a Class.
    NativeEntry {
        class: "Ljava/lang/Class;",
        name: "getClassifier",
        sig: "()Lkotlin/reflect/KClassifier;",
        instance: true,
        f: class_get_classifier,
    },
    // OkHttp adds a query parameter with a null value without `=`; dexvm
    // throws a NullPointerException for it.
    NativeEntry {
        class: "Lokhttp3/HttpUrl$Builder;",
        name: "addQueryParameter",
        sig: "(Ljava/lang/String;Ljava/lang/String;)Lokhttp3/HttpUrl$Builder;",
        instance: true,
        f: url_builder_add_query_parameter,
    },
    NativeEntry {
        class: "Lokhttp3/HttpUrl$Builder;",
        name: "addEncodedQueryParameter",
        sig: "(Ljava/lang/String;Ljava/lang/String;)Lokhttp3/HttpUrl$Builder;",
        instance: true,
        f: url_builder_add_query_parameter,
    },
    // `memo` is a non-null JsonObject in the extensions library (an empty
    // one by default); dexvm starts it as null.
    NativeEntry {
        class: "Leu/kanade/tachiyomi/source/model/SManga;",
        name: "getMemo",
        sig: "()Lkotlinx/serialization/json/JsonObject;",
        instance: true,
        f: get_memo,
    },
    NativeEntry {
        class: "Leu/kanade/tachiyomi/source/model/SChapter;",
        name: "getMemo",
        sig: "()Lkotlinx/serialization/json/JsonObject;",
        instance: true,
        f: get_memo,
    },
];

/// Adds the supertypes dexvm leaves out of its built-in classes. In Kotlin
/// a suspend lambda is its own continuation (`SuspendLambda` extends
/// `ContinuationImpl`), and compiled code casts it to `Continuation`;
/// dexvm declares both lambda classes without that interface, so the
/// cast throws a ClassCastException. Call once per VM after it is created.
pub fn complete_class_hierarchy(vm: &mut Vm) -> Result<(), JvmError> {
    let continuation = vm.ensure_class_by_desc("Lkotlin/coroutines/Continuation;")?;
    for lambda in [
        "Lkotlin/coroutines/jvm/internal/SuspendLambda;",
        "Lkotlin/coroutines/jvm/internal/RestrictedSuspendLambda;",
    ] {
        let class = vm.ensure_class_by_desc(lambda)? as usize;
        let interfaces = &mut vm.classes[class].interfaces;
        if !interfaces.contains(&continuation) {
            interfaces.push(continuation);
        }
    }
    Ok(())
}

fn fatal(message: &str) -> NatErr {
    NatErr::Fatal(JvmError::Fatal(message.to_string()))
}

/// Passes a Java exception thrown by a called method on as a throw.
fn rethrow(e: JvmError) -> NatErr {
    match e {
        JvmError::Uncaught(throwable) => NatErr::Throw(throwable),
        other => NatErr::Fatal(other),
    }
}

/// `Regex.Companion.escape(String)`: the text quoted for the regex engine
/// dexvm compiles patterns with.
/// `CookieManager.setCookie(url, value)`: `value` is a `Set-Cookie` header
/// value for `url`.
fn cookie_manager_set_cookie(vm: &mut Vm, args: &[JValue]) -> Result<JValue, NatErr> {
    let (Some(url), Some(value)) = (vm.str_of_jvalue(args[1]), vm.str_of_jvalue(args[2])) else {
        return Ok(JValue::Null);
    };
    match url::Url::parse(&url) {
        Ok(url) => crate::cookie_store::record_set_cookie_headers(&url, &[value]),
        Err(e) => log::warn!("CookieManager.setCookie: invalid URL {url:?}: {e}"),
    }
    Ok(JValue::Null)
}

/// `CookieManager.getCookie(url)`: the `Cookie` header value for `url`, or
/// null when there are none.
fn cookie_manager_get_cookie(vm: &mut Vm, args: &[JValue]) -> Result<JValue, NatErr> {
    let cookies = vm
        .str_of_jvalue(args[1])
        .and_then(|url| url::Url::parse(&url).ok())
        .and_then(|url| crate::cookie_store::get_user_agent_and_cookie_header_for_url(&url).1);
    Ok(match cookies {
        Some(cookies) => vm.alloc_string(&cookies),
        None => JValue::Null,
    })
}

fn cookie_manager_accept(_vm: &mut Vm, _args: &[JValue]) -> Result<JValue, NatErr> {
    Ok(JValue::Null)
}

fn regex_companion_escape(vm: &mut Vm, args: &[JValue]) -> Result<JValue, NatErr> {
    let Some(text) = vm.str_of_jvalue(args[1]) else {
        return Err(NatErr::Throw(
            vm.err_npe_msg("Regex.escape: literal is null"),
        ));
    };
    Ok(vm.alloc_string(&fancy_regex::escape(&text)))
}

/// `Mutex.lock(owner)`: dexvm's `lock()`; extensions run single-threaded,
/// so the owner does not change the outcome.
fn mutex_lock_with_owner(vm: &mut Vm, args: &[JValue]) -> Result<JValue, NatErr> {
    vm.invoke_virtual_args(
        args[0],
        "lock",
        "(Lkotlin/coroutines/Continuation;)Ljava/lang/Object;",
        vec![args[2]],
    )
    .map_err(rethrow)
}

/// `Mutex.tryLock(owner)`: dexvm's `tryLock()`.
fn mutex_try_lock_with_owner(vm: &mut Vm, args: &[JValue]) -> Result<JValue, NatErr> {
    vm.invoke_virtual_args(args[0], "tryLock", "()Z", Vec::new())
        .map_err(rethrow)
}

/// `Mutex.unlock(owner)`: dexvm's `unlock()`.
fn mutex_unlock_with_owner(vm: &mut Vm, args: &[JValue]) -> Result<JValue, NatErr> {
    vm.invoke_virtual_args(args[0], "unlock", "()V", Vec::new())
        .map_err(rethrow)
}

/// `async { block }`: runs the block at once (extensions run
/// single-threaded) and keeps its result or the exception it threw.
fn async_default(vm: &mut Vm, args: &[JValue]) -> Result<JValue, NatErr> {
    let (value, error) = match vm.invoke_virtual_args(
        args[3],
        "invoke",
        "(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;",
        vec![args[0], JValue::Null],
    ) {
        Ok(value) => (value, JValue::Null),
        Err(JvmError::Uncaught(throwable)) => (JValue::Null, JValue::Obj(throwable)),
        Err(other) => return Err(NatErr::Fatal(other)),
    };
    vm.alloc_native(
        "Lkotlinx/coroutines/Deferred;",
        Native::Deferred { value, error },
    )
    .map_err(NatErr::Fatal)
}

/// `Deferred.await()`: the result, or the exception of the block.
fn deferred_await(vm: &mut Vm, args: &[JValue]) -> Result<JValue, NatErr> {
    match vm.payload_of(args[0]) {
        Some(Native::Deferred {
            error: JValue::Obj(throwable),
            ..
        }) => Err(NatErr::Throw(throwable)),
        Some(Native::Deferred { value, .. }) => Ok(value),
        _ => Err(NatErr::Throw(vm.err_npe())),
    }
}

/// `awaitAll(Collection)`: the results in order; the first exception of a
/// block is thrown.
fn await_all_collection(vm: &mut Vm, args: &[JValue]) -> Result<JValue, NatErr> {
    if args[0].is_null() {
        return Err(NatErr::Throw(vm.err_npe()));
    }
    let iterator = vm
        .invoke_virtual(args[0], "iterator", "()Ljava/util/Iterator;")
        .map_err(rethrow)?;
    let mut values = Vec::new();
    while vm
        .invoke_virtual(iterator, "hasNext", "()Z")
        .map_err(rethrow)?
        .as_int()
        != 0
    {
        let deferred = vm
            .invoke_virtual(iterator, "next", "()Ljava/lang/Object;")
            .map_err(rethrow)?;
        values.push(deferred_await(vm, &[deferred, JValue::Null])?);
    }
    vm.alloc_native("Ljava/util/ArrayList;", Native::List(values))
        .map_err(NatErr::Fatal)
}

/// `HttpUrl.Builder.addQueryParameter`/`addEncodedQueryParameter(name,
/// value)`: appends `name=value`, or `name` alone for a null value as
/// OkHttp does. Like dexvm, the text is added as it is.
fn url_builder_add_query_parameter(vm: &mut Vm, args: &[JValue]) -> Result<JValue, NatErr> {
    let Some(name) = vm.str_of_jvalue(args[1]) else {
        return Err(NatErr::Throw(
            vm.err_npe_msg("query parameter name is null"),
        ));
    };
    let parameter = if args[2].is_null() {
        name
    } else {
        match vm.str_of_jvalue(args[2]) {
            Some(value) => format!("{name}={value}"),
            None => return Err(NatErr::Throw(vm.err_npe())),
        }
    };
    let Some(Native::HttpUrl(url)) = vm.payload_of(args[0]) else {
        return Err(NatErr::Throw(vm.err_npe()));
    };
    let without_fragment = url.split('#').next().unwrap_or_default();
    let query = match without_fragment.split_once('?') {
        Some((_, existing)) if !existing.is_empty() => format!("{existing}&{parameter}"),
        _ => parameter,
    };
    let query = vm.alloc_string(&query);
    vm.invoke_virtual_args(
        args[0],
        "encodedQuery",
        "(Ljava/lang/String;)Lokhttp3/HttpUrl$Builder;",
        vec![query],
    )
    .map_err(rethrow)
}

/// `memo` of an SManga/SChapter; a missing one is set to an empty
/// JsonObject, so later changes to it are kept.
fn get_memo(vm: &mut Vm, args: &[JValue]) -> Result<JValue, NatErr> {
    let entry = args[0];
    let memo = match vm.payload_of(entry) {
        Some(Native::SManga { memo, .. }) | Some(Native::SChapter { memo, .. }) => memo,
        _ => return Err(NatErr::Throw(vm.err_npe())),
    };
    if !memo.is_null() {
        return Ok(memo);
    }
    let memo = vm
        .alloc_native(
            "Lkotlinx/serialization/json/JsonObject;",
            Native::Json(JsonVal::Object(Vec::new())),
        )
        .map_err(NatErr::Fatal)?;
    vm.invoke_virtual_args(
        entry,
        "setMemo",
        "(Lkotlinx/serialization/json/JsonObject;)V",
        vec![memo],
    )
    .map_err(rethrow)?;
    Ok(memo)
}

/// `awaitAll(vararg deferreds)`: dexvm's `awaitAll(Collection)` over the
/// array as a list.
fn await_all_array(vm: &mut Vm, args: &[JValue]) -> Result<JValue, NatErr> {
    let list = vm
        .invoke_static(
            "Lkotlin/collections/ArraysKt;",
            "asList",
            "([Ljava/lang/Object;)Ljava/util/List;",
            vec![args[0]],
        )
        .map_err(rethrow)?;
    vm.invoke_static(
        "Lkotlinx/coroutines/AwaitKt;",
        "awaitAll",
        "(Ljava/util/Collection;Lkotlin/coroutines/Continuation;)Ljava/lang/Object;",
        vec![list, args[1]],
    )
    .map_err(rethrow)
}

/// `KType.getClassifier()` on dexvm's representation: the class itself.
fn class_get_classifier(_vm: &mut Vm, args: &[JValue]) -> Result<JValue, NatErr> {
    Ok(args[0])
}

/// `DateTimeFormatter.withZone`: a copy of the formatter with the zone.
/// dexvm's `ZoneId` does not keep the zone name (it only carries one for
/// `TimeZone`), so an unknown zone keeps the formatter's current zone.
fn formatter_with_zone(vm: &mut Vm, args: &[JValue]) -> Result<JValue, NatErr> {
    let Some(Native::DateFormatter { pattern, zone }) = vm.payload_of(args[0]) else {
        return Err(fatal(
            "DateTimeFormatter.withZone: receiver is not a formatter",
        ));
    };
    let zone = match vm.payload_of(args[1]) {
        Some(Native::TimeZone(name)) => name,
        _ => zone,
    };
    vm.alloc_native(
        "Ljava/time/format/DateTimeFormatter;",
        Native::DateFormatter { pattern, zone },
    )
    .map_err(NatErr::Fatal)
}

/// `DateTimeFormatterBuilder.parseCaseInsensitive`: dexvm parses only
/// numeric fields, where case does not matter, so it returns `this`.
fn builder_parse_case_insensitive(_vm: &mut Vm, args: &[JValue]) -> Result<JValue, NatErr> {
    Ok(args[0])
}

/// `Character.toTitleCase(char)`: upper case, except for the Unicode
/// digraphs that have a separate title case form.
fn character_to_title_case(_vm: &mut Vm, args: &[JValue]) -> Result<JValue, NatErr> {
    let code = args[0].as_int() as u32;
    let title = match code {
        0x01C4..=0x01C6 => 0x01C5,
        0x01C7..=0x01C9 => 0x01C8,
        0x01CA..=0x01CC => 0x01CB,
        0x01F1..=0x01F3 => 0x01F2,
        _ => char::from_u32(code)
            .map(|c| {
                let mut upper = c.to_uppercase();
                match (upper.next(), upper.next()) {
                    (Some(u), None) if (u as u32) <= 0xFFFF => u as u32,
                    _ => code,
                }
            })
            .unwrap_or(code),
    };
    Ok(JValue::Int(title as i32))
}

/// `IntProgression.iterator()` (also reached for `IntRange`, its
/// subclass): an `IntIterator` whose payload is the progression cursor
/// (next value, last value, step); a step of 0 marks it as exhausted.
fn int_progression_iterator(vm: &mut Vm, args: &[JValue]) -> Result<JValue, NatErr> {
    let cursor = match vm.payload_of(args[0]) {
        Some(Native::IntProgression(first, last, step)) => {
            Native::IntProgression(first, last, step)
        }
        Some(Native::IntRange(first, last)) => Native::IntProgression(first, last, 1),
        _ => {
            return Err(fatal(
                "IntProgression.iterator: receiver is not a progression",
            ))
        }
    };
    vm.alloc_native("Lkotlin/collections/IntIterator;", cursor)
        .map_err(NatErr::Fatal)
}

/// Whether an `IntIterator` cursor has a value left: dexvm's IntRange
/// cursor (next, last) or the progression cursor (next, last, step).
fn int_cursor_has_next(cursor: &Native) -> Option<bool> {
    match *cursor {
        Native::IntRange(next, last) => Some(next <= last),
        Native::IntProgression(next, last, step) => {
            Some((step > 0 && next <= last) || (step < 0 && next >= last))
        }
        _ => None,
    }
}

/// `IntIterator.hasNext()` for both cursor kinds.
fn int_iterator_has_next(vm: &mut Vm, args: &[JValue]) -> Result<JValue, NatErr> {
    let has_next = vm
        .payload_of(args[0])
        .and_then(|cursor| int_cursor_has_next(&cursor));
    match has_next {
        Some(has_next) => Ok(JValue::Int(i32::from(has_next))),
        None => Err(NatErr::Throw(vm.err_npe())),
    }
}

/// `IntIterator.nextInt()` for both cursor kinds; past the end it throws
/// NoSuchElementException like Kotlin.
fn int_iterator_next_int(vm: &mut Vm, args: &[JValue]) -> Result<JValue, NatErr> {
    let Some(cursor) = vm.payload_of(args[0]) else {
        return Err(NatErr::Throw(vm.err_npe()));
    };
    match int_cursor_has_next(&cursor) {
        None => return Err(NatErr::Throw(vm.err_npe())),
        Some(false) => {
            return Err(NatErr::Throw(
                vm.throwable_of("Ljava/util/NoSuchElementException;", ""),
            ))
        }
        Some(true) => {}
    }
    let (value, advanced) = match cursor {
        // Stepping past `Int.MAX_VALUE` or `Int.MIN_VALUE` ends the iteration.
        Native::IntRange(next, last) => (
            next,
            next.checked_add(1)
                .map_or(Native::IntRange(1, 0), |n| Native::IntRange(n, last)),
        ),
        Native::IntProgression(next, last, step) => (
            next,
            next.checked_add(step)
                .map_or(Native::IntProgression(next, last, 0), |n| {
                    Native::IntProgression(n, last, step)
                }),
        ),
        _ => unreachable!("int_cursor_has_next accepted only cursors"),
    };
    vm.arena.objects[args[0].as_obj() as usize].native = Some(advanced);
    Ok(JValue::Int(value))
}

/// `IntIterator.next()`: the boxed `nextInt()` of the receiver, dispatched
/// virtually so iterator subclasses keep their own `nextInt`.
fn int_iterator_next(vm: &mut Vm, args: &[JValue]) -> Result<JValue, NatErr> {
    let value = vm
        .invoke_virtual_args(args[0], "nextInt", "()I", Vec::new())
        .map_err(rethrow)?;
    vm.alloc_native("Ljava/lang/Integer;", Native::IntBox(value.as_int()))
        .map_err(NatErr::Fatal)
}

/// `new Buffer()`: an empty byte store, unless one is already attached.
fn okio_buffer_init(vm: &mut Vm, args: &[JValue]) -> Result<JValue, NatErr> {
    let object = &mut vm.arena.objects[args[0].as_obj() as usize];
    if object.native.is_none() {
        object.native = Some(Native::OkioBuf {
            bytes: Vec::new(),
            pos: 0,
        });
    }
    Ok(JValue::Null)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vm() -> Vm {
        register();
        let mut vm = Vm::new(Vec::new(), Box::new(std::io::sink())).expect("empty VM boots");
        complete_class_hierarchy(&mut vm).expect("class hierarchy completes");
        vm
    }

    fn call(vm: &mut Vm, receiver: JValue, name: &str, sig: &str, args: Vec<JValue>) -> JValue {
        vm.invoke_virtual_args(receiver, name, sig, args)
            .unwrap_or_else(|e| panic!("{name}{sig} failed: {e:?}"))
    }

    #[test]
    fn cookie_manager_uses_the_cookie_store() {
        crate::cookie_store::init_cookie_store();
        let mut vm = vm();
        let manager = vm
            .invoke_static(
                "Landroid/webkit/CookieManager;",
                "getInstance",
                "()Landroid/webkit/CookieManager;",
                vec![],
            )
            .unwrap();
        let url = vm.alloc_string("https://cookie-manager.example/");
        let get = |vm: &mut Vm| {
            let value = call(
                vm,
                manager,
                "getCookie",
                "(Ljava/lang/String;)Ljava/lang/String;",
                vec![url],
            );
            vm.str_of_jvalue(value)
        };
        assert_eq!(get(&mut vm), None);

        let cookie = vm.alloc_string("adult=1; Domain=cookie-manager.example; Path=/");
        call(
            &mut vm,
            manager,
            "setCookie",
            "(Ljava/lang/String;Ljava/lang/String;)V",
            vec![url, cookie],
        );
        assert_eq!(get(&mut vm).as_deref(), Some("adult=1"));
        assert_eq!(
            crate::cookie_store::get_user_agent_and_cookie_header("cookie-manager.example").1,
            Some("adult=1".to_string())
        );
    }

    #[test]
    fn suspend_lambdas_are_continuations() {
        let mut vm = vm();
        let continuation = vm
            .ensure_class_by_desc("Lkotlin/coroutines/Continuation;")
            .unwrap();
        for lambda in [
            "Lkotlin/coroutines/jvm/internal/SuspendLambda;",
            "Lkotlin/coroutines/jvm/internal/RestrictedSuspendLambda;",
        ] {
            let class = vm.ensure_class_by_desc(lambda).unwrap();
            assert!(vm.is_assignable(class, continuation).unwrap(), "{lambda}");
        }
    }

    #[test]
    fn progression_iterator_counts_down_as_int_iterator() {
        let mut vm = vm();
        let progression = vm
            .alloc_native(
                "Lkotlin/ranges/IntProgression;",
                Native::IntProgression(3, 1, -1),
            )
            .unwrap();
        let iterator = call(
            &mut vm,
            progression,
            "iterator",
            "()Ljava/util/Iterator;",
            vec![],
        );
        let int_iterator = vm
            .ensure_class_by_desc("Lkotlin/collections/IntIterator;")
            .unwrap();
        let class = vm.object_class(iterator).unwrap();
        assert!(vm.is_assignable(class, int_iterator).unwrap());

        let mut values = Vec::new();
        while call(&mut vm, iterator, "hasNext", "()Z", vec![]).as_int() != 0 {
            values.push(call(&mut vm, iterator, "nextInt", "()I", vec![]).as_int());
        }
        assert_eq!(values, [3, 2, 1]);
        assert!(matches!(
            vm.invoke_virtual_args(iterator, "nextInt", "()I", vec![]),
            Err(JvmError::Uncaught(_))
        ));
    }

    #[test]
    fn int_iterator_next_boxes_values() {
        let mut vm = vm();
        let range = vm
            .alloc_native("Lkotlin/ranges/IntRange;", Native::IntRange(5, 6))
            .unwrap();
        let iterator = call(&mut vm, range, "iterator", "()Ljava/util/Iterator;", vec![]);
        let boxed = call(&mut vm, iterator, "next", "()Ljava/lang/Object;", vec![]);
        assert!(matches!(vm.payload_of(boxed), Some(Native::IntBox(5))));
        assert_eq!(
            call(&mut vm, iterator, "nextInt", "()I", vec![]).as_int(),
            6
        );
        assert_eq!(
            call(&mut vm, iterator, "hasNext", "()Z", vec![]).as_int(),
            0
        );
    }

    #[test]
    fn new_buffer_reads_empty() {
        let mut vm = vm();
        let class = vm.ensure_class_by_desc("Lokio/Buffer;").unwrap();
        let empty = JValue::Obj(vm.arena.alloc(class, Vec::new(), None));
        call(&mut vm, empty, "<init>", "()V", vec![]);
        let text = call(&mut vm, empty, "readUtf8", "()Ljava/lang/String;", vec![]);
        assert_eq!(vm.str_of_jvalue(text).as_deref(), Some(""));
    }
}
