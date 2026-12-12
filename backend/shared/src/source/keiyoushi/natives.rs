//! Java and Kotlin library methods and static fields that dexvm does not
//! provide: methods are added through its process-wide native registry,
//! fields to the classes of each VM ([`complete_classes`]). Without them an
//! extension that uses one stops with a resolution error.

use std::sync::Once;

use dexvm::vm::error::JvmError;
use dexvm::vm::object::{ArrayData, JsonVal, Native};
use dexvm::vm::{NatErr, NativeEntry};
use dexvm::{JValue, Vm};

/// Registers the methods below once per process, before the first VM is
/// created (dexvm installs them into every VM created afterwards).
pub fn register() {
    static REGISTER: Once = Once::new();
    REGISTER.call_once(|| dexvm::vm::native::register_global(TABLE));
}

const TABLE: &[NativeEntry] = &[
    NativeEntry {
        class: "Ljava/net/URI;",
        name: "getQuery",
        sig: "()Ljava/lang/String;",
        instance: true,
        f: uri_get_query,
    },
    NativeEntry {
        class: "Ljava/time/format/DateTimeFormatter;",
        name: "ofPattern",
        sig: "(Ljava/lang/String;)Ljava/time/format/DateTimeFormatter;",
        instance: false,
        f: formatter_of_pattern,
    },
    // dexvm's `Instant.parse` knows no offsets (`+09:00`) and answers null
    // where Kotlin throws.
    NativeEntry {
        class: "Lkotlin/time/Instant$Companion;",
        name: "parse",
        sig: "(Ljava/lang/CharSequence;)Lkotlin/time/Instant;",
        instance: true,
        f: instant_parse,
    },
    NativeEntry {
        class: "Lkotlin/time/Instant$Companion;",
        name: "parseOrNull",
        sig: "(Ljava/lang/CharSequence;)Lkotlin/time/Instant;",
        instance: true,
        f: instant_parse_or_null,
    },
    // Instant beyond what dexvm has: the sources keep the time of their last
    // check in one and compare it with now.
    NativeEntry {
        class: "Lkotlin/time/Instant$Companion;",
        name: "getDISTANT_PAST",
        sig: "()Lkotlin/time/Instant;",
        instance: true,
        f: instant_distant_past,
    },
    NativeEntry {
        class: "Lkotlin/time/Instant$Companion;",
        name: "fromEpochSeconds",
        sig: "(JJ)Lkotlin/time/Instant;",
        instance: true,
        f: instant_from_epoch_seconds,
    },
    NativeEntry {
        class: "Lkotlin/time/Instant$Companion;",
        name: "fromEpochSeconds$default",
        sig: "(Lkotlin/time/Instant$Companion;JJILjava/lang/Object;)Lkotlin/time/Instant;",
        instance: false,
        f: instant_from_epoch_seconds_default,
    },
    NativeEntry {
        class: "Lkotlin/time/Instant;",
        name: "compareTo",
        sig: "(Lkotlin/time/Instant;)I",
        instance: true,
        f: instant_compare_to,
    },
    NativeEntry {
        class: "Lkotlin/time/Instant;",
        name: "compareTo",
        sig: "(Ljava/lang/Object;)I",
        instance: true,
        f: instant_compare_to,
    },
    NativeEntry {
        class: "Lkotlin/time/Instant;",
        name: "minus-UwyO8pc",
        sig: "(Lkotlin/time/Instant;)J",
        instance: true,
        f: instant_until,
    },
    NativeEntry {
        class: "Lkotlin/time/Instant;",
        name: "plus-LRDsOJo",
        sig: "(J)Lkotlin/time/Instant;",
        instance: true,
        f: instant_plus,
    },
    NativeEntry {
        class: "Lkotlin/time/Instant;",
        name: "toString",
        sig: "()Ljava/lang/String;",
        instance: true,
        f: instant_to_string,
    },
    // dexvm ignores zones when it converts times; the offset only has to exist.
    NativeEntry {
        class: "Ljava/time/ZoneOffset;",
        name: "ofHours",
        sig: "(I)Ljava/time/ZoneOffset;",
        instance: false,
        f: zone_offset_of_hours,
    },
    // `Build` has static fields alone, like `Build.VERSION`.
    NativeEntry {
        class: "Landroid/os/Build;",
        name: "toString",
        sig: "()Ljava/lang/String;",
        instance: true,
        f: build_to_string,
    },
    // The first step of `suspendCoroutine`/`suspendCancellableCoroutine`.
    NativeEntry {
        class: "Lkotlin/coroutines/intrinsics/IntrinsicsKt;",
        name: "intercepted",
        sig: "(Lkotlin/coroutines/Continuation;)Lkotlin/coroutines/Continuation;",
        instance: false,
        f: continuation_intercepted,
    },
    // `suspendCancellableCoroutine`: `Call.enqueue` of dexvm runs the call
    // and its callback at once, so the continuation is resumed by the time
    // its result is asked for.
    NativeEntry {
        class: "Lkotlinx/coroutines/CancellableContinuationImpl;",
        name: "<init>",
        sig: "(Lkotlin/coroutines/Continuation;I)V",
        instance: true,
        f: continuation_noop,
    },
    NativeEntry {
        class: "Lkotlinx/coroutines/CancellableContinuationImpl;",
        name: "initCancellability",
        sig: "()V",
        instance: true,
        f: continuation_noop,
    },
    NativeEntry {
        class: "Lkotlinx/coroutines/CancellableContinuationImpl;",
        name: "invokeOnCancellation",
        sig: "(Lkotlin/jvm/functions/Function1;)V",
        instance: true,
        f: continuation_noop,
    },
    NativeEntry {
        class: "Lkotlinx/coroutines/CancellableContinuationImpl;",
        name: "resume",
        sig: "(Ljava/lang/Object;Lkotlin/jvm/functions/Function1;)V",
        instance: true,
        f: continuation_resume,
    },
    NativeEntry {
        class: "Lkotlinx/coroutines/CancellableContinuationImpl;",
        name: "resume",
        sig: "(Ljava/lang/Object;Lkotlin/jvm/functions/Function3;)V",
        instance: true,
        f: continuation_resume,
    },
    NativeEntry {
        class: "Lkotlinx/coroutines/CancellableContinuationImpl;",
        name: "resumeWith",
        sig: "(Ljava/lang/Object;)V",
        instance: true,
        f: continuation_resume,
    },
    NativeEntry {
        class: "Lkotlinx/coroutines/CancellableContinuationImpl;",
        name: "getResult",
        sig: "()Ljava/lang/Object;",
        instance: true,
        f: continuation_get_result,
    },
    // The extensions implement this interface; see `complete_classes`.
    NativeEntry {
        class: "Lokhttp3/Callback;",
        name: "toString",
        sig: "()Ljava/lang/String;",
        instance: true,
        f: build_to_string,
    },
    // `Call.await` of keiyoushi replaces the stack trace of a failure.
    NativeEntry {
        class: "Ljava/lang/Throwable;",
        name: "setStackTrace",
        sig: "([Ljava/lang/StackTraceElement;)V",
        instance: true,
        f: continuation_noop,
    },
    NativeEntry {
        class: "Leu/kanade/tachiyomi/network/HttpException;",
        name: "setStackTrace",
        sig: "([Ljava/lang/StackTraceElement;)V",
        instance: true,
        f: continuation_noop,
    },
    NativeEntry {
        class: "Ljava/net/URI;",
        name: "getFragment",
        sig: "()Ljava/lang/String;",
        instance: true,
        f: uri_get_fragment,
    },
    NativeEntry {
        class: "Lkotlin/jvm/internal/markers/KMappedMarker;",
        name: "toString",
        sig: "()Ljava/lang/String;",
        instance: true,
        f: build_to_string,
    },
    NativeEntry {
        class: "Leu/kanade/tachiyomi/source/model/UpdateStrategy;",
        name: "values",
        sig: "()[Leu/kanade/tachiyomi/source/model/UpdateStrategy;",
        instance: false,
        f: update_strategy_values,
    },
    // A new `SManga` has no strategy in dexvm; `when` over it would throw.
    NativeEntry {
        class: "Leu/kanade/tachiyomi/source/model/SManga;",
        name: "getUpdate_strategy",
        sig: "()Leu/kanade/tachiyomi/source/model/UpdateStrategy;",
        instance: true,
        f: smanga_update_strategy,
    },
    // `SManga.initialized`, read and written by copies of a manga. rakuyomi
    // does not use it and dexvm's manga has no place for it: always false.
    NativeEntry {
        class: "Leu/kanade/tachiyomi/source/model/SManga;",
        name: "getInitialized",
        sig: "()Z",
        instance: true,
        f: smanga_initialized,
    },
    NativeEntry {
        class: "Leu/kanade/tachiyomi/source/model/SManga;",
        name: "setInitialized",
        sig: "(Z)V",
        instance: true,
        f: continuation_noop,
    },
    // dexvm reads the predicate's boxed Boolean as a number and panics.
    NativeEntry {
        class: "Lkotlin/collections/CollectionsKt;",
        name: "removeAll",
        sig: "(Ljava/util/List;Lkotlin/jvm/functions/Function1;)Z",
        instance: false,
        f: collections_remove_all,
    },
    // dexvm's version keeps the host in front of the path, so
    // `setUrlWithoutDomain` stored "host/path" and no title of it opened.
    NativeEntry {
        class: "Ljava/net/URI;",
        name: "getPath",
        sig: "()Ljava/lang/String;",
        instance: true,
        f: uri_get_path,
    },
    // dexvm creates a class only when it has a shim or a native method;
    // `Build.VERSION` has static fields alone, so this entry makes it exist.
    NativeEntry {
        class: "Landroid/os/Build$VERSION;",
        name: "toString",
        sig: "()Ljava/lang/String;",
        instance: true,
        f: build_to_string,
    },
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
    // Sources ask with this whether the app has a newer method, above all
    // `SChapter.getThumbnail`. Without it the whole call failed.
    NativeEntry {
        class: "Ljava/lang/Class;",
        name: "getMethod",
        sig: "(Ljava/lang/String;[Ljava/lang/Class;)Ljava/lang/reflect/Method;",
        instance: true,
        f: class_get_method,
    },
    // dexvm creates a class only when it has a shim or a native method.
    NativeEntry {
        class: "Ljava/lang/NoSuchMethodException;",
        name: "describeConstable",
        sig: "()Ljava/util/Optional;",
        instance: true,
        f: continuation_noop,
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
pub fn complete_classes(vm: &mut Vm) -> Result<(), JvmError> {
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
    add_static_fields(vm)
}

/// The Android version the extensions see.
const SDK_INT: i32 = 34;
const ANDROID_RELEASE: &str = "14";

/// Adds the static fields dexvm's classes lack.
fn add_static_fields(vm: &mut Vm) -> Result<(), JvmError> {
    const BUILD_VERSION: &str = "Landroid/os/Build$VERSION;";
    set_static(vm, BUILD_VERSION, "SDK_INT", "I", JValue::Int(SDK_INT))?;
    let release = vm.alloc_string(ANDROID_RELEASE);
    set_static(vm, BUILD_VERSION, "RELEASE", "Ljava/lang/String;", release)?;

    // Kotlin's order; `when` over the enum goes by the ordinal. dexvm has
    // only `ONLY_FETCH_ONCE`, with the ordinal of `ALWAYS_UPDATE`.
    const UPDATE_STRATEGY: &str = "Leu/kanade/tachiyomi/source/model/UpdateStrategy;";
    for (ordinal, name) in [(0, "ALWAYS_UPDATE"), (1, "ONLY_FETCH_ONCE")] {
        let value = vm.alloc_native(
            UPDATE_STRATEGY,
            Native::Enum {
                name: name.into(),
                ordinal,
            },
        )?;
        set_static(vm, UPDATE_STRATEGY, name, UPDATE_STRATEGY, value)?;
    }

    const COMPANION: &str = "Lkotlin/time/Instant$Companion;";
    let companion = vm.alloc_native(COMPANION, Native::Opaque)?;
    set_static(
        vm,
        "Lkotlin/time/Instant;",
        "Companion",
        COMPANION,
        companion,
    )?;

    // Resuming goes through the `Continuation` interfaces.
    let continuation_impl =
        vm.ensure_class_by_desc("Lkotlinx/coroutines/CancellableContinuationImpl;")? as usize;
    for desc in [
        "Lkotlin/coroutines/Continuation;",
        "Lkotlinx/coroutines/CancellableContinuation;",
    ] {
        let interface = vm.ensure_class_by_desc(desc);
        if let Ok(interface) = interface {
            vm.classes[continuation_impl].interfaces.push(interface);
        }
    }

    // Interfaces whose entry in the table only makes the class exist.
    for desc in [
        "Lokhttp3/Callback;",
        "Lkotlin/jvm/internal/markers/KMappedMarker;",
    ] {
        let id = vm.ensure_class_by_desc(desc)? as usize;
        let class = &mut vm.classes[id];
        class.is_interface = true;
        class.is_abstract = true;
        class.access_flags |= 0x0200 | 0x0400; // interface, abstract
    }

    let exception = vm.ensure_class_by_desc("Ljava/lang/Exception;")?;
    let no_method = vm.ensure_class_by_desc("Ljava/lang/NoSuchMethodException;")? as usize;
    vm.classes[no_method].superclass = Some(exception);

    // Instants compare with each other (e.g. `maxOf`).
    let instant = vm.ensure_class_by_desc("Lkotlin/time/Instant;")? as usize;
    let comparable = vm.ensure_class_by_desc("Ljava/lang/Comparable;")?;
    if !vm.classes[instant].interfaces.contains(&comparable) {
        vm.classes[instant].interfaces.push(comparable);
    }

    // A Kotlin `object`: calls go through its instance.
    const APP_INFO: &str = "Leu/kanade/tachiyomi/AppInfo;";
    let app_info = vm.alloc_native(APP_INFO, Native::Opaque)?;
    set_static(vm, APP_INFO, "INSTANCE", APP_INFO, app_info)?;

    for (name, value) in [
        ("MANUFACTURER", "Google"),
        ("MODEL", "Pixel 8"),
        ("ID", "UP1A.231005.007"),
    ] {
        let value = vm.alloc_string(value);
        set_static(vm, "Landroid/os/Build;", name, "Ljava/lang/String;", value)?;
    }

    const ZONE_OFFSET: &str = "Ljava/time/ZoneOffset;";
    let zone_id = vm.ensure_class_by_desc("Ljava/time/ZoneId;")?;
    let zone_offset = vm.ensure_class_by_desc(ZONE_OFFSET)? as usize;
    vm.classes[zone_offset].superclass = Some(zone_id);
    let utc = vm.alloc_native(ZONE_OFFSET, Native::TimeZone("Z".to_string()))?;
    set_static(vm, ZONE_OFFSET, "UTC", ZONE_OFFSET, utc)
}

/// Sets a static field of a class, declaring the field if it is missing.
fn set_static(
    vm: &mut Vm,
    class: &str,
    name: &str,
    ty: &str,
    value: JValue,
) -> Result<(), JvmError> {
    let id = vm.ensure_class_by_desc(class)?;
    let key = (vm.intern(name), vm.intern(ty));
    let class = &mut vm.classes[id as usize];
    match class.static_fields.get(&key).copied() {
        Some((owner, offset)) => {
            let owner = &mut vm.classes[owner as usize];
            owner.statics[offset as usize] = value;
            owner.statics_lazy[offset as usize] = None;
        }
        None => {
            let offset = class.statics.len() as u32;
            class.statics.push(value);
            class.statics_lazy.push(None);
            class.static_fields.insert(key, (id, offset));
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

/// `URI.getQuery()`: the decoded query, or null without one.
fn uri_get_query(vm: &mut Vm, args: &[JValue]) -> Result<JValue, NatErr> {
    let Some(Native::URI(uri)) = vm.payload_of(args[0]) else {
        return Err(fatal("URI.getQuery: receiver is not a URI"));
    };
    let without_fragment = uri.split_once('#').map_or(uri.as_str(), |(head, _)| head);
    Ok(match without_fragment.split_once('?') {
        Some((_, query)) => {
            let query = percent_encoding::percent_decode_str(query).decode_utf8_lossy();
            vm.alloc_string(&query)
        }
        None => JValue::Null,
    })
}

/// `DateTimeFormatter.ofPattern(pattern)`, without the locale dexvm's
/// method takes (and ignores).
fn formatter_of_pattern(vm: &mut Vm, args: &[JValue]) -> Result<JValue, NatErr> {
    let Some(pattern) = vm.str_of_jvalue(args[0]) else {
        return Err(NatErr::Throw(
            vm.err_npe_msg("DateTimeFormatter.ofPattern: pattern is null"),
        ));
    };
    vm.alloc_native(
        "Ljava/time/format/DateTimeFormatter;",
        Native::DateFormatter {
            pattern,
            zone: String::new(),
        },
    )
    .map_err(NatErr::Fatal)
}

fn build_to_string(vm: &mut Vm, _args: &[JValue]) -> Result<JValue, NatErr> {
    Ok(vm.alloc_string("android.os.Build"))
}

/// Kotlin's `Instant.DISTANT_PAST` in epoch milliseconds.
const DISTANT_PAST_MILLIS: i64 = -3_217_862_419_200_001;

fn millis_of_instant(vm: &mut Vm, value: JValue) -> Result<i64, NatErr> {
    match vm.payload_of(value) {
        Some(Native::EpochMillis(millis)) => Ok(millis),
        _ => Err(NatErr::Throw(vm.err_npe_msg("Instant expected"))),
    }
}

fn instant_distant_past(vm: &mut Vm, _args: &[JValue]) -> Result<JValue, NatErr> {
    new_instant(vm, DISTANT_PAST_MILLIS)
}

fn epoch_seconds_millis(seconds: JValue, nanos: i64) -> i64 {
    let JValue::Long(seconds) = seconds else {
        return 0;
    };
    seconds
        .saturating_mul(1000)
        .saturating_add(nanos.div_euclid(1_000_000))
}

/// `Instant.fromEpochSeconds(seconds, nanosecondAdjustment)`.
fn instant_from_epoch_seconds(vm: &mut Vm, args: &[JValue]) -> Result<JValue, NatErr> {
    let nanos = match args[2] {
        JValue::Long(nanos) => nanos,
        _ => 0,
    };
    new_instant(vm, epoch_seconds_millis(args[1], nanos))
}

/// The same call with arguments left out (bit 1 of the mask: no adjustment).
fn instant_from_epoch_seconds_default(vm: &mut Vm, args: &[JValue]) -> Result<JValue, NatErr> {
    let nanos = match args[2] {
        JValue::Long(nanos) if args[3].as_int() & 2 == 0 => nanos,
        _ => 0,
    };
    new_instant(vm, epoch_seconds_millis(args[1], nanos))
}

fn instant_compare_to(vm: &mut Vm, args: &[JValue]) -> Result<JValue, NatErr> {
    let this = millis_of_instant(vm, args[0])?;
    let other = millis_of_instant(vm, args[1])?;
    Ok(JValue::Int(this.cmp(&other) as i32))
}

/// `Instant.minus(Instant)`: the duration between them, which dexvm keeps in
/// milliseconds.
fn instant_until(vm: &mut Vm, args: &[JValue]) -> Result<JValue, NatErr> {
    let this = millis_of_instant(vm, args[0])?;
    let other = millis_of_instant(vm, args[1])?;
    Ok(JValue::Long(this.saturating_sub(other)))
}

/// `Instant.plus(Duration)`.
fn instant_plus(vm: &mut Vm, args: &[JValue]) -> Result<JValue, NatErr> {
    let this = millis_of_instant(vm, args[0])?;
    let JValue::Long(duration) = args[1] else {
        return Err(fatal("Instant.plus: duration is not a long"));
    };
    new_instant(vm, this.saturating_add(duration))
}

/// `Instant.toString()`: ISO 8601 in UTC.
fn instant_to_string(vm: &mut Vm, args: &[JValue]) -> Result<JValue, NatErr> {
    let millis = millis_of_instant(vm, args[0])?;
    let text = match chrono::DateTime::from_timestamp_millis(millis) {
        Some(time) => time.to_rfc3339_opts(chrono::SecondsFormat::AutoSi, true),
        // Only the distant past and future are outside chrono's range.
        None if millis < 0 => "-100001-12-31T23:59:59.999999999Z".to_string(),
        None => "+100000-01-01T00:00:00Z".to_string(),
    };
    Ok(vm.alloc_string(&text))
}

/// `Class.getMethod(name, parameterTypes)`: there is no reflective access, so
/// every method is missing. None of those the sources ask for this way exists
/// here.
fn class_get_method(vm: &mut Vm, args: &[JValue]) -> Result<JValue, NatErr> {
    let name = vm.str_of_jvalue(args[1]).unwrap_or_default();
    Err(NatErr::Throw(
        vm.throwable_of("Ljava/lang/NoSuchMethodException;", name),
    ))
}

/// `ZoneOffset.ofHours(hours)`.
fn zone_offset_of_hours(vm: &mut Vm, args: &[JValue]) -> Result<JValue, NatErr> {
    let hours = args[0].as_int();
    if !(-18..=18).contains(&hours) {
        return Err(NatErr::Throw(
            vm.err_iae(format!("ZoneOffset.ofHours: {hours} is out of range")),
        ));
    }
    let name = match hours {
        0 => "Z".to_string(),
        _ => format!("{hours:+03}:00"),
    };
    vm.alloc_native("Ljava/time/ZoneOffset;", Native::TimeZone(name))
        .map_err(NatErr::Fatal)
}

/// Epoch milliseconds of an ISO 8601 date and time. The offset is `Z`,
/// `+hh`, `+hhmm` or `+hh:mm`; without one the time counts as UTC, as in
/// dexvm's own parser.
fn iso_millis(text: &str) -> Option<i64> {
    let text = match text.strip_suffix(['Z', 'z']) {
        Some(local) => format!("{local}+00:00"),
        None => text.to_string(),
    };
    chrono::DateTime::parse_from_str(&text, "%Y-%m-%dT%H:%M:%S%.f%#z")
        .map(|time| time.timestamp_millis())
        .or_else(|_| {
            chrono::NaiveDateTime::parse_from_str(&text, "%Y-%m-%dT%H:%M:%S%.f")
                .map(|time| time.and_utc().timestamp_millis())
        })
        .ok()
}

fn new_instant(vm: &mut Vm, millis: i64) -> Result<JValue, NatErr> {
    vm.alloc_native("Lkotlin/time/Instant;", Native::EpochMillis(millis))
        .map_err(NatErr::Fatal)
}

/// `Instant.parse(text)`.
fn instant_parse(vm: &mut Vm, args: &[JValue]) -> Result<JValue, NatErr> {
    let text = vm.str_of_jvalue(args[1]).unwrap_or_default();
    match iso_millis(&text) {
        Some(millis) => new_instant(vm, millis),
        None => Err(NatErr::Throw(
            vm.err_iae(format!("Instant.parse: not an instant: {text:?}")),
        )),
    }
}

/// `Instant.parseOrNull(text)`.
fn instant_parse_or_null(vm: &mut Vm, args: &[JValue]) -> Result<JValue, NatErr> {
    match vm.str_of_jvalue(args[1]).as_deref().and_then(iso_millis) {
        Some(millis) => new_instant(vm, millis),
        None => Ok(JValue::Null),
    }
}

/// `intercepted()`: there is no dispatcher to move to, the continuation
/// stays as it is.
fn continuation_intercepted(_vm: &mut Vm, args: &[JValue]) -> Result<JValue, NatErr> {
    Ok(args[0])
}

/// Cancelling is not possible: a call is over when `enqueue` returns.
fn continuation_noop(_vm: &mut Vm, _args: &[JValue]) -> Result<JValue, NatErr> {
    Ok(JValue::Null)
}

/// `resume(value, …)` and `resumeWith(result)`: keeps the value, or the
/// `Result.Failure` of a failed call, until `getResult`.
fn continuation_resume(vm: &mut Vm, args: &[JValue]) -> Result<JValue, NatErr> {
    let JValue::Obj(id) = args[0] else {
        return Err(fatal("continuation: no receiver"));
    };
    vm.arena.objects[id as usize].native = Some(Native::List(vec![args[1]]));
    Ok(JValue::Null)
}

/// `getResult()`: the value the continuation was resumed with, or the
/// exception of the failure.
fn continuation_get_result(vm: &mut Vm, args: &[JValue]) -> Result<JValue, NatErr> {
    let Some(Native::List(result)) = vm.payload_of(args[0]) else {
        // Waiting would need another thread to resume it.
        return Err(fatal("suspendCancellableCoroutine: not resumed"));
    };
    let value = result[0];
    match vm.payload_of(value) {
        Some(Native::ResultFailure(JValue::Obj(error))) => Err(NatErr::Throw(error)),
        _ => Ok(value),
    }
}

/// `URI.getPath()`: the decoded path without scheme and host, or null for an
/// opaque URI like `mailto:`.
fn uri_get_path(vm: &mut Vm, args: &[JValue]) -> Result<JValue, NatErr> {
    let Some(Native::URI(uri)) = vm.payload_of(args[0]) else {
        return Err(fatal("URI.getPath: receiver is not a URI"));
    };
    let end = uri.find(['?', '#']).unwrap_or(uri.len());
    let mut rest = &uri[..end];
    // A colon before the first slash ends the scheme.
    let scheme = rest
        .split_once(':')
        .filter(|(scheme, _)| !scheme.contains('/'));
    if let Some((_, after)) = scheme {
        if !after.starts_with('/') {
            return Ok(JValue::Null);
        }
        rest = after;
    }
    if let Some(authority) = rest.strip_prefix("//") {
        rest = authority.find('/').map_or("", |start| &authority[start..]);
    }
    let path = percent_encoding::percent_decode_str(rest).decode_utf8_lossy();
    Ok(vm.alloc_string(&path))
}

/// `URI.getFragment()`: the decoded fragment, or null without one.
fn uri_get_fragment(vm: &mut Vm, args: &[JValue]) -> Result<JValue, NatErr> {
    let Some(Native::URI(uri)) = vm.payload_of(args[0]) else {
        return Err(fatal("URI.getFragment: receiver is not a URI"));
    };
    Ok(match uri.split_once('#') {
        Some((_, fragment)) => {
            let fragment = percent_encoding::percent_decode_str(fragment).decode_utf8_lossy();
            vm.alloc_string(&fragment)
        }
        None => JValue::Null,
    })
}

/// A constant of `UpdateStrategy`, as its static field holds it.
fn update_strategy(vm: &mut Vm, name: &str) -> Result<JValue, NatErr> {
    const CLASS: &str = "Leu/kanade/tachiyomi/source/model/UpdateStrategy;";
    let field = dexvm::vm::FieldRef {
        name: vm.intern(name),
        ty: vm.intern(CLASS),
        class_desc: vm.intern(CLASS),
    };
    vm.static_field_get(field).map_err(rethrow)
}

/// `SManga.update_strategy`: `ALWAYS_UPDATE` unless the extension set one.
fn smanga_update_strategy(vm: &mut Vm, args: &[JValue]) -> Result<JValue, NatErr> {
    let Some(Native::SManga {
        update_strategy: set,
        ..
    }) = vm.payload_of(args[0])
    else {
        return Err(NatErr::Throw(vm.err_npe_msg("SManga expected")));
    };
    if set.is_null_ref() {
        update_strategy(vm, "ALWAYS_UPDATE")
    } else {
        Ok(set)
    }
}

/// `CollectionsKt.removeAll(list, predicate)`.
fn collections_remove_all(vm: &mut Vm, args: &[JValue]) -> Result<JValue, NatErr> {
    let Some(Native::List(items)) = vm.payload_of(args[0]) else {
        return Err(NatErr::Throw(vm.err_iae("not a mutable list")));
    };
    let mut kept = Vec::with_capacity(items.len());
    for item in &items {
        let result = vm
            .invoke_virtual_args(
                args[1],
                "invoke",
                "(Ljava/lang/Object;)Ljava/lang/Object;",
                vec![*item],
            )
            .map_err(rethrow)?;
        let matches = match result {
            JValue::Int(value) => value != 0,
            _ => matches!(vm.payload_of(result), Some(Native::BoolBox(true))),
        };
        if !matches {
            kept.push(*item);
        }
    }
    let removed = kept.len() != items.len();
    vm.arena.objects[args[0].as_obj() as usize].native = Some(Native::List(kept));
    Ok(JValue::Int(removed.into()))
}

fn smanga_initialized(_vm: &mut Vm, _args: &[JValue]) -> Result<JValue, NatErr> {
    Ok(JValue::Int(0))
}

/// `UpdateStrategy.values()`: the constants in Kotlin's order.
fn update_strategy_values(vm: &mut Vm, _args: &[JValue]) -> Result<JValue, NatErr> {
    let values = vec![
        update_strategy(vm, "ALWAYS_UPDATE")?,
        update_strategy(vm, "ONLY_FETCH_ONCE")?,
    ];
    vm.alloc_native(
        "[Leu/kanade/tachiyomi/source/model/UpdateStrategy;",
        Native::Array(ArrayData::Obj(values)),
    )
    .map_err(NatErr::Fatal)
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
        complete_classes(&mut vm).expect("classes complete");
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

    fn static_field(vm: &mut Vm, class: &str, name: &str, ty: &str) -> JValue {
        let field = dexvm::vm::FieldRef {
            name: vm.intern(name),
            ty: vm.intern(ty),
            class_desc: vm.intern(class),
        };
        vm.static_field_get(field)
            .unwrap_or_else(|e| panic!("{class}->{name} failed: {e:?}"))
    }

    #[test]
    fn uri_query_is_decoded() {
        let mut vm = vm();
        let mut query = |uri: &str| {
            let uri = vm
                .alloc_native("Ljava/net/URI;", Native::URI(uri.to_string()))
                .unwrap();
            let value = call(&mut vm, uri, "getQuery", "()Ljava/lang/String;", vec![]);
            vm.str_of_jvalue(value)
        };
        assert_eq!(
            query("https://a.example/p?a=1&b=x%20y+z#top").as_deref(),
            Some("a=1&b=x y+z")
        );
        assert_eq!(query("/p?").as_deref(), Some(""));
        assert_eq!(query("https://a.example/p#a?b"), None);
    }

    #[test]
    fn date_formatter_takes_a_pattern_alone() {
        let mut vm = vm();
        let pattern = vm.alloc_string("yyyy-MM-dd");
        let formatter = vm
            .invoke_static(
                "Ljava/time/format/DateTimeFormatter;",
                "ofPattern",
                "(Ljava/lang/String;)Ljava/time/format/DateTimeFormatter;",
                vec![pattern],
            )
            .unwrap();
        let text = call(
            &mut vm,
            formatter,
            "toString",
            "()Ljava/lang/String;",
            vec![],
        );
        assert_eq!(vm.str_of_jvalue(text).as_deref(), Some("yyyy-MM-dd"));
    }

    #[test]
    fn missing_static_fields_exist() {
        let mut vm = vm();
        let sdk = static_field(&mut vm, "Landroid/os/Build$VERSION;", "SDK_INT", "I");
        assert_eq!(sdk.as_int(), SDK_INT);

        const UPDATE_STRATEGY: &str = "Leu/kanade/tachiyomi/source/model/UpdateStrategy;";
        for (ordinal, name) in [(0, "ALWAYS_UPDATE"), (1, "ONLY_FETCH_ONCE")] {
            let value = static_field(&mut vm, UPDATE_STRATEGY, name, UPDATE_STRATEGY);
            assert!(
                matches!(
                    vm.payload_of(value),
                    Some(Native::Enum { ordinal: o, .. }) if o == ordinal
                ),
                "{name}"
            );
        }

        let companion = static_field(
            &mut vm,
            "Lkotlin/time/Instant;",
            "Companion",
            "Lkotlin/time/Instant$Companion;",
        );
        let text = vm.alloc_string("1970-01-01T00:00:01Z");
        let instant = call(
            &mut vm,
            companion,
            "parse",
            "(Ljava/lang/CharSequence;)Lkotlin/time/Instant;",
            vec![text],
        );
        let millis = call(&mut vm, instant, "toEpochMilliseconds", "()J", vec![]);
        assert!(matches!(millis, JValue::Long(1000)), "{millis:?}");
    }

    #[test]
    fn instants_with_offsets_parse() {
        for (text, millis) in [
            ("1970-01-01T00:00:01Z", Some(1000)),
            ("1970-01-01T09:00:01+09:00", Some(1000)),
            ("1969-12-31T23:00:01.250-0100", Some(1250)),
            ("1970-01-01T02:00:01+02", Some(1000)),
            ("1970-01-01T00:00:01", Some(1000)),
            ("1970-01-01", None),
            ("soon", None),
        ] {
            assert_eq!(iso_millis(text), millis, "{text}");
        }

        let mut vm = vm();
        let companion = vm
            .alloc_native("Lkotlin/time/Instant$Companion;", Native::Opaque)
            .unwrap();
        let text = vm.alloc_string("soon");
        let none = call(
            &mut vm,
            companion,
            "parseOrNull",
            "(Ljava/lang/CharSequence;)Lkotlin/time/Instant;",
            vec![text],
        );
        assert!(none.is_null_ref());
        assert!(matches!(
            vm.invoke_virtual_args(
                companion,
                "parse",
                "(Ljava/lang/CharSequence;)Lkotlin/time/Instant;",
                vec![text],
            ),
            Err(JvmError::Uncaught(_))
        ));
    }

    #[test]
    fn instants_compare_and_add() {
        let mut vm = vm();
        const INSTANT: &str = "Lkotlin/time/Instant;";
        let companion = static_field(
            &mut vm,
            INSTANT,
            "Companion",
            "Lkotlin/time/Instant$Companion;",
        );
        let past = call(
            &mut vm,
            companion,
            "getDISTANT_PAST",
            "()Lkotlin/time/Instant;",
            vec![],
        );
        // As `fromEpochSeconds(1)` compiles: the adjustment is left out.
        let one = vm
            .invoke_static(
                "Lkotlin/time/Instant$Companion;",
                "fromEpochSeconds$default",
                "(Lkotlin/time/Instant$Companion;JJILjava/lang/Object;)Lkotlin/time/Instant;",
                vec![
                    companion,
                    JValue::Long(1),
                    JValue::Long(0),
                    JValue::Int(2),
                    JValue::Null,
                ],
            )
            .unwrap();
        let compare = call(
            &mut vm,
            past,
            "compareTo",
            "(Lkotlin/time/Instant;)I",
            vec![one],
        );
        assert_eq!(compare.as_int(), -1);
        let later = call(
            &mut vm,
            one,
            "plus-LRDsOJo",
            "(J)Lkotlin/time/Instant;",
            vec![JValue::Long(500)],
        );
        let between = call(
            &mut vm,
            later,
            "minus-UwyO8pc",
            "(Lkotlin/time/Instant;)J",
            vec![one],
        );
        assert!(matches!(between, JValue::Long(500)), "{between:?}");
        let text = call(&mut vm, later, "toString", "()Ljava/lang/String;", vec![]);
        assert_eq!(
            vm.str_of_jvalue(text).as_deref(),
            Some("1970-01-01T00:00:01.500Z")
        );
        for (a, b) in [(past, later), (later, past)] {
            let max = vm
                .invoke_static(
                    "Lkotlin/comparisons/ComparisonsKt;",
                    "maxOf",
                    "(Ljava/lang/Comparable;Ljava/lang/Comparable;)Ljava/lang/Comparable;",
                    vec![a, b],
                )
                .unwrap();
            assert!(matches!(
                vm.payload_of(max),
                Some(Native::EpochMillis(1500))
            ));
        }
    }

    #[test]
    fn app_info_build_and_zone_offset_exist() {
        let mut vm = vm();
        const APP_INFO: &str = "Leu/kanade/tachiyomi/AppInfo;";
        let app_info = static_field(&mut vm, APP_INFO, "INSTANCE", APP_INFO);
        let version = call(
            &mut vm,
            app_info,
            "getVersionName",
            "()Ljava/lang/String;",
            vec![],
        );
        assert!(vm.str_of_jvalue(version).is_some());

        for name in ["MANUFACTURER", "MODEL", "ID"] {
            let value = static_field(&mut vm, "Landroid/os/Build;", name, "Ljava/lang/String;");
            assert!(vm.str_of_jvalue(value).is_some(), "{name}");
        }

        const ZONE_OFFSET: &str = "Ljava/time/ZoneOffset;";
        let utc = static_field(&mut vm, ZONE_OFFSET, "UTC", ZONE_OFFSET);
        let zone_id = vm.ensure_class_by_desc("Ljava/time/ZoneId;").unwrap();
        let class = vm.object_class(utc).unwrap();
        assert!(vm.is_assignable(class, zone_id).unwrap());
        let eight = vm
            .invoke_static(
                ZONE_OFFSET,
                "ofHours",
                "(I)Ljava/time/ZoneOffset;",
                vec![JValue::Int(-8)],
            )
            .unwrap();
        assert!(matches!(
            vm.payload_of(eight),
            Some(Native::TimeZone(name)) if name == "-08:00"
        ));
    }

    #[test]
    fn cancellable_continuation_keeps_the_result() {
        let mut vm = vm();
        let impl_class = "Lkotlinx/coroutines/CancellableContinuationImpl;";
        let continuation = vm.alloc_native(impl_class, Native::Opaque).unwrap();
        let class = vm.object_class(continuation).unwrap();
        let interface = vm
            .ensure_class_by_desc("Lkotlin/coroutines/Continuation;")
            .unwrap();
        assert!(vm.is_assignable(class, interface).unwrap());

        let value = vm.alloc_string("response");
        call(
            &mut vm,
            continuation,
            "resume",
            "(Ljava/lang/Object;Lkotlin/jvm/functions/Function3;)V",
            vec![value, JValue::Null],
        );
        let result = call(
            &mut vm,
            continuation,
            "getResult",
            "()Ljava/lang/Object;",
            vec![],
        );
        assert_eq!(vm.str_of_jvalue(result).as_deref(), Some("response"));

        // `resumeWithException`: a `Result.Failure`, thrown by `getResult`.
        let error = JValue::Obj(vm.err_iae("boom"));
        let failure = vm
            .invoke_static(
                "Lkotlin/ResultKt;",
                "createFailure",
                "(Ljava/lang/Throwable;)Ljava/lang/Object;",
                vec![error],
            )
            .unwrap();
        call(
            &mut vm,
            continuation,
            "resumeWith",
            "(Ljava/lang/Object;)V",
            vec![failure],
        );
        assert!(matches!(
            vm.invoke_virtual_args(continuation, "getResult", "()Ljava/lang/Object;", vec![]),
            Err(JvmError::Uncaught(_))
        ));
    }

    #[test]
    fn callback_and_mapped_marker_are_interfaces() {
        let mut vm = vm();
        for desc in [
            "Lokhttp3/Callback;",
            "Lkotlin/jvm/internal/markers/KMappedMarker;",
        ] {
            let id = vm.ensure_class_by_desc(desc).unwrap();
            assert!(vm.classes[id as usize].is_interface, "{desc}");
        }
    }

    #[test]
    fn uri_path_comes_without_the_host() {
        let mut vm = vm();
        let mut path = |uri: &str| {
            let uri = vm
                .alloc_native("Ljava/net/URI;", Native::URI(uri.to_string()))
                .unwrap();
            let value = call(&mut vm, uri, "getPath", "()Ljava/lang/String;", vec![]);
            vm.str_of_jvalue(value)
        };
        assert_eq!(
            path("https://a.example/manga/x%20y/?page=2#top").as_deref(),
            Some("/manga/x y/")
        );
        assert_eq!(path("//a.example/manga/x").as_deref(), Some("/manga/x"));
        assert_eq!(path("https://a.example?q=1").as_deref(), Some(""));
        assert_eq!(path("/manga/x?a=b").as_deref(), Some("/manga/x"));
        assert_eq!(path("manga/a:b").as_deref(), Some("manga/a:b"));
        assert_eq!(path("mailto:a@b.example"), None);
    }

    #[test]
    fn get_method_throws_no_such_method() {
        let mut vm = vm();
        let class = vm
            .alloc_native("Ljava/lang/Class;", Native::Opaque)
            .unwrap();
        let name = vm.alloc_string("getThumbnail");
        let error = vm
            .invoke_virtual_args(
                class,
                "getMethod",
                "(Ljava/lang/String;[Ljava/lang/Class;)Ljava/lang/reflect/Method;",
                vec![name, JValue::Null],
            )
            .unwrap_err();
        let JvmError::Uncaught(error) = error else {
            panic!("not a Java exception: {error:?}");
        };
        // Catchable as an `Exception`.
        let exception = vm.ensure_class_by_desc("Ljava/lang/Exception;").unwrap();
        let class = vm.arena.objects[error as usize].class;
        assert_eq!(vm.classes[class as usize].superclass, Some(exception));
    }

    #[test]
    fn uri_fragment_is_decoded() {
        let mut vm = vm();
        let mut fragment = |uri: &str| {
            let uri = vm
                .alloc_native("Ljava/net/URI;", Native::URI(uri.to_string()))
                .unwrap();
            let value = call(&mut vm, uri, "getFragment", "()Ljava/lang/String;", vec![]);
            vm.str_of_jvalue(value)
        };
        assert_eq!(fragment("/p?q#a%20b").as_deref(), Some("a b"));
        assert_eq!(fragment("/p?q"), None);
    }

    #[test]
    fn update_strategy_lists_its_constants() {
        let mut vm = vm();
        const CLASS: &str = "Leu/kanade/tachiyomi/source/model/UpdateStrategy;";
        let values = vm
            .invoke_static(
                CLASS,
                "values",
                "()[Leu/kanade/tachiyomi/source/model/UpdateStrategy;",
                vec![],
            )
            .unwrap();
        let Some(Native::Array(ArrayData::Obj(values))) = vm.payload_of(values) else {
            panic!("not an object array");
        };
        assert_eq!(values.len(), 2);
        // The same objects as the static fields: `==` compares identity.
        let first = static_field(&mut vm, CLASS, "ALWAYS_UPDATE", CLASS);
        assert_eq!(values[0].as_obj(), first.as_obj());
    }

    #[test]
    fn a_new_manga_updates_always() {
        let mut vm = vm();
        const CLASS: &str = "Leu/kanade/tachiyomi/source/model/UpdateStrategy;";
        let companion = vm
            .alloc_native(
                "Leu/kanade/tachiyomi/source/model/SManga$Companion;",
                Native::Opaque,
            )
            .unwrap();
        let manga = call(
            &mut vm,
            companion,
            "create",
            "()Leu/kanade/tachiyomi/source/model/SManga;",
            vec![],
        );
        let strategy = call(
            &mut vm,
            manga,
            "getUpdate_strategy",
            "()Leu/kanade/tachiyomi/source/model/UpdateStrategy;",
            vec![],
        );
        let always = static_field(&mut vm, CLASS, "ALWAYS_UPDATE", CLASS);
        assert_eq!(strategy.as_obj(), always.as_obj());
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
