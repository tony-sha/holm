# Holm Android R8 / ProGuard rules

# Preserve readable stack traces and generic/annotation metadata for reflection.
-keepattributes SourceFile,LineNumberTable
-keepattributes Signature,InnerClasses,EnclosingMethod,*Annotation*

# --- UniFFI / JNA native bindings ---
-keep class com.sun.jna.** { *; }
-keep interface com.sun.jna.** { *; }
-keep class uniffi.holm_ffi.** { *; }
-keep interface uniffi.holm_ffi.** { *; }
-keepclassmembers class * extends com.sun.jna.Structure {
    public *;
}
-keepclassmembers class * extends com.sun.jna.Callback {
    public *;
}
-keepclasseswithmembernames class * {
    native <methods>;
}
-dontwarn java.awt.**
-dontwarn java.beans.**

# --- ZXing QR generation & decoding ---
-keep class com.google.zxing.** { *; }
-keep interface com.google.zxing.** { *; }

# --- CameraX ---
-keep class androidx.camera.core.** { *; }
-keep class androidx.camera.camera2.** { *; }
-keep class androidx.camera.lifecycle.** { *; }
-keep class androidx.camera.view.** { *; }
-keep class * implements androidx.camera.core.impl.Quirk { *; }
-keep class * extends androidx.camera.core.impl.CameraConfig { *; }

# --- Jetpack Glance AppWidgets (ready for WS-A widget receivers & actions) ---
-keep class * extends androidx.glance.appwidget.GlanceAppWidgetReceiver {
    public <init>();
}
-keep class * extends androidx.glance.appwidget.GlanceAppWidget { *; }
-keep class * implements androidx.glance.appwidget.action.ActionCallback {
    public <init>();
    public java.lang.Object onAction(...);
}
-keep class androidx.glance.** { *; }
-dontwarn androidx.glance.**

# --- WorkManager workers (instantiated reflectively by WorkManager) ---
-keep class * extends androidx.work.ListenableWorker {
    public <init>(android.content.Context, androidx.work.WorkerParameters);
}
-keep class * extends androidx.work.InputMerger {
    public <init>();
}
-keep class app.holm.reminders.ReminderWorker {
    public <init>(android.content.Context, androidx.work.WorkerParameters);
}
-keep class androidx.work.impl.WorkDatabase { *; }

# --- Kotlin Serialization (defensive keep rules for reflective serializers) ---
-keepattributes *Annotation*, InnerClasses
-dontnote kotlinx.serialization.AnnotationsKt
-keepclassmembers class kotlinx.serialization.json.** {
    *** Companion;
}
-keepclasseswithmembers class kotlinx.serialization.json.** {
    kotlinx.serialization.KSerializer serializer(...);
}
-keep,includedescriptorclasses class **$$serializer { *; }
-keepclassmembers class * {
    @kotlinx.serialization.Serializable <fields>;
}
-keepclassmembers class * {
    static ** Companion;
}
-keepclasseswithmembers class * {
    @kotlinx.serialization.Serializable <init>(...);
}
-dontwarn kotlinx.serialization.**

# --- Jetpack Compose runtime ---
-keep class androidx.compose.runtime.** { *; }
-dontwarn androidx.compose.ui.tooling.**

# --- OkHttp / TLS optional providers ---
-dontwarn okhttp3.**
-dontwarn okio.**
-dontwarn javax.annotation.**
-dontwarn javax.naming.**
-dontwarn org.conscrypt.**
-dontwarn org.openjsse.**
-dontwarn org.bouncycastle.**

# --- AndroidX Security Crypto / Tink ---
-keep class com.google.crypto.tink.proto.** { *; }
-dontwarn com.google.errorprone.annotations.**
-dontwarn com.google.j2objc.annotations.**
-dontwarn org.codehaus.mojo.animal_sniffer.**
