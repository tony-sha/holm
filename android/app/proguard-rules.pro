# Keep UniFFI / JNA bindings intact
-keep class com.sun.jna.** { *; }
-keep interface com.sun.jna.** { *; }
-keep class uniffi.holm_ffi.** { *; }
-keepclassmembers class * extends com.sun.jna.Structure {
    public *;
}
-keepclassmembers class * extends com.sun.jna.Callback {
    public *;
}
