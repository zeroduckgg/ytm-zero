@echo off
setlocal
cd /d "%~dp0"
where git >nul 2>&1 || ( echo Git belum terpasang. Pasang dari https://git-scm.com/download/win lalu jalankan lagi. & pause & exit /b 1 )
if not exist .git git init -b main
git config user.name >nul 2>&1 || git config user.name "zeroduckgg"
git config user.email >nul 2>&1 || git config user.email "zeroduckgg@users.noreply.github.com"
git remote get-url origin >nul 2>&1 || git remote add origin https://github.com/zeroduckgg/ytm-zero.git
git add -A
git commit -m "Perbarui YTM Zero" || echo (tidak ada perubahan baru untuk di-commit)
echo Jendela login GitHub akan terbuka di browser pada unggahan pertama.
git push -u origin main && goto :selesai
echo.
echo Repositori di GitHub berisi berkas yang belum ada di komputer ini. Menggabungkan dulu...
git fetch origin || ( echo Gagal mengambil data dari GitHub. Cek koneksi dan nama repositori zeroduckgg/ytm-zero. & pause & exit /b 1 )
rem Bila ada berkas yang sama, isi dari komputer ini yang dipakai.
git merge origin/main --allow-unrelated-histories -X ours -m "Gabungkan dengan isi awal repositori" || ( echo Penggabungan gagal. Kirim pesan di atas. & pause & exit /b 1 )
git push -u origin main || ( echo Masih gagal mengunggah. Kirim pesan di atas. & pause & exit /b 1 )
:selesai
echo Selesai: https://github.com/zeroduckgg/ytm-zero
pause
