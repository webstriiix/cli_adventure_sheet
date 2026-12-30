# Panduan agent: CLI Adventure Sheet

Aplikasi terminal (Rust, ratatui) untuk character sheet D&D 5e, dengan D&D Beyond
sebagai acuan tampilan. Datanya ada di server terpisah,
[backend_adventure_sheet](https://github.com/webstriiix/backend_adventure_sheet).

File ini berisi aturan yang tetap. Status terakhir, keputusan, dan pekerjaan
berikutnya ada di [HANDOFF.md](HANDOFF.md). Cara pakai aplikasi ada di
[README.md](README.md). Kalau dokumen dan kode berbeda, kode yang benar; perbaiki
dokumennya di PR yang sama.

## Perintah

```bash
cargo run                                               # jalankan aplikasi
cargo fmt --all --check                                 # wajib lolos
cargo test --locked --workspace --features headless     # wajib lolos, sama dengan CI
cargo test --locked -p adventure_sheet_core <nama>      # satu tes saat mengerjakan
```

- Butuh Rust 1.97.1 atau lebih baru.
- Compile dari nol memakai banyak RAM dan sekitar 3 GB disk per worktree karena Bevy.
  Jangan menjalankan banyak build sekaligus di laptop.
- Mencoba layar tanpa terminal: `cargo build --features headless`, lalu
  `CAD_API_URL=... target/debug/cli-adventure-sheet --headless file.scenario`.
  Contoh skenario ada di `scripts/e2e/scenarios/`.
- `scripts/e2e/run.sh` menguji aplikasi dengan backend sungguhan. Ia butuh Docker, tmux,
  `sqlx-cli`, repo backend (`E2E_BACKEND_REPO`), dan data compendium yang tidak ada di git.

## Peta kode

| Tempat | Isi |
|---|---|
| `crates/core` | Paket `adventure_sheet_core`: aturan D&D, data, koneksi server, PDF. Dipakai juga oleh versi Android |
| `crates/core/src/state.rs` | `Core`: akun, karakter yang terbuka, compendium, builder |
| `crates/core/src/sheet/` | Angka dan perubahan di sheet: actions, combat, spells, dice, PDF |
| `crates/core/src/builder/` | Pilihan saat membuat karakter dan cara menyimpannya |
| `crates/core/src/client/` | Panggilan HTTP. Bentuk JSON-nya ada di `models/` |
| `src/app/` | `App` membungkus `Core`: kursor, popup, tombol (`events/`), mouse, dadu |
| `src/ui/` | Menggambar layar. `ui/fx.rs` untuk animasi |
| `src/dice_scene/` | Dadu 3D dengan Bevy, di proses kedua |
| `packaging/`, `.github/workflows/release.yml` | Rilis ke GitHub, AUR, Homebrew, Chocolatey |

## Aturan kode

1. `crates/core` tidak boleh memakai ratatui, crossterm, atau Bevy.
2. `src/ui` tidak menghitung aturan D&D. Ambil angka dari `Core`: `speed()`,
   `initiative()`, `skill_check()`, `saving_throw()`, dan seterusnya.
3. Kursor dan popup tinggal di `App`, `UiState`, atau `BuilderUi`, bukan di `Core`.
4. Jangan memakai `println!` atau `eprintln!` selama layar terminal aktif. Log ditulis ke
   folder state pengguna lewat `crates/core/src/utils/logs.rs`, tanpa token login.
5. Tombol baru harus didaftarkan di `SECTIONS` (`src/ui/shortcuts.rs`). Kalau tombol sheet
   itu hanya membaca, daftarkan juga di `only_reads` (`src/app/events/sheet/mod.rs`);
   selain itu ia ditolak selama data server belum datang.
6. Baris petunjuk bawah harus tetap memperlihatkan `Esc back` di lebar 120 kolom.
7. Cari class, background, dan species dengan id, bukan nama: edisi PHB dan XPHB bernama
   sama. Fitur bernama sama juga bisa milik class lain, misalnya "Unarmored Defense".
8. `Core::long_rest` harus tetap tanpa nilai balik, karena branch Android memakainya.
9. Perubahan bentuk JSON server harus dicek ke `API_DOCUMENTATION.md` di repo backend.
   CLI yang sudah terpasang bisa bertemu server versi lama, jadi field baru dari server
   dibuat opsional.

## Larangan

Repo ini publik.

- Jangan memasukkan data compendium, kalimat dari buku D&D, atau teks class homebrew ke
  kode, tes, atau pesan commit. Tulis aturan dengan kalimat sendiri.
- Jangan memasukkan logo, gambar, font, atau suara milik D&D Beyond atau game lain.
- Jangan memasukkan password, token, kunci tanda tangan Android, atau karakter milik orang.
- Jangan push langsung ke `main`, dan jangan force push. Semua perubahan lewat PR.
- Jangan membuat atau push tag `v*`. Tag langsung menerbitkan rilis ke semua kanal, jadi
  hanya pemilik repo yang melakukannya.
- Jangan me-merge `feature-android` ke `main` sebelum pemilik memutuskan.
- Jangan me-merge branch atau commit dari sebelum 22 Des 2026. Riwayat `main` sudah ditulis
  ulang untuk membuang teks buku, dan merge akan mengembalikannya.
- Jangan mengubah nama job `test`, `build`, atau `package` di `release.yml` tanpa mengubah
  ruleset `main`, karena ketiganya wajib lolos.

## Versi dan rilis

`A.B.C`: A untuk rilis stabil, B untuk fitur, C untuk perbaikan bug. Fitur kecil tetap
menaikkan B.

1. PR menaikkan versi di `Cargo.toml`, `Cargo.lock`, dan `packaging/aur/PKGBUILD`.
2. Tunggu PR itu di-merge dan workflow `Release` di `main` selesai.
3. Baru beri pemilik perintah tag, lengkap dengan hash commit-nya. Tag yang di-push sebelum
   PR versi di-merge pasti gagal.

Rinciannya ada di `packaging/README.md` dan `packaging/aur/README.md`.

## Tugas untuk worker

Setiap tugas menyebut tujuan, file yang boleh disentuh, konteks yang terkait, dan tes yang
harus lolos. Satu worker memakai satu worktree dan satu branch.

Selesai berarti `cargo fmt` dan tes di atas lolos. Laporkan file yang berubah, perintah yang
dijalankan beserta hasilnya, dan yang belum beres atau belum diuji. Pemberi tugas tetap
membaca diff dan menjalankan tesnya sendiri.

Kalau sebuah keputusan atau status berubah, perbarui `HANDOFF.md` di PR yang sama.
