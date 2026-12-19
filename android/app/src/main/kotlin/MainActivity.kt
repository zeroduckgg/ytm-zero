package id.pribadi.ytm

import android.app.NativeActivity

/** Back hanya menyembunyikan aplikasi, supaya tampilan tidak perlu dibuat ulang. */
class MainActivity : NativeActivity() {
    @Deprecated("Dipakai karena predictive back dimatikan di manifest")
    override fun onBackPressed() {
        moveTaskToBack(true)
    }
}
