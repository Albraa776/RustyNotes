# RustyNotes ProGuard/R8 rules for the release build.
# The Rust side reaches Kotlin classes and methods through JNI reflection
# (call_method), so the whole host package must be kept intact.

-keep class dev.dioxus.main.** { *; }
-keepclasseswithmembernames class * {
    native <methods>;
}
-keepattributes *Annotation*, Signature, InnerClasses, EnclosingMethod, Exceptions

# androidx.biometric / appcompat optional references
-dontwarn org.jetbrains.annotations.**
-dontwarn javax.annotation.**
