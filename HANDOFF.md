# Handoff: CLI Adventure Sheet

Keadaan per 30 Des 2026. Aturan yang tetap ada di [AGENTS.md](AGENTS.md).

## Status

- Versi terakhir: **0.13.0** (30 Des 2026), terbit di GitHub, AUR, dan Homebrew. Di
  Chocolatey masih menunggu moderator.
- `main` berisi 0.14.0, terbit setelah pemilik push tag `v0.14.0`. Isinya: condition
  memberi advantage atau disadvantage, mode bisa dipilih sejak lemparan pertama (A, S, N,
  dan Tab di daftar roll), dan damage dua tangan untuk senjata versatile.
- Branch `feat/save-conditions` berisi 0.15.0: condition dan konsentrasi disimpan di server
  lewat `GET` dan `PUT` `/characters/{id}/conditions` dan `/characters/{id}/concentration`.
  Server yang belum punya endpoint itu (404) tetap dipakai, dan keduanya disimpan di
  komputer saja.
- Server online butuh CLI 0.13.0 ke atas. Versi lebih lama bisa menimpa HP dan skor dari
  server dengan angka lama.
- 711 tes lolos di Linux dan 1 dilewati (`bevy_draws_the_dice`, butuh GPU).
- Yang sudah ada: login dan alamat server, builder karakter, sheet lengkap, impor JSON,
  export PDF dan JSON, dadu 3D, mouse, animasi, cache, daftar tombol `?`.

## Pekerjaan berikutnya

Belum ada yang diminta secara khusus. Tanyakan prioritas ke pemilik sebelum memulai.
Kekurangan yang diketahui:

**Aturan dan sheet**
- Dueling versi 2014 belum dihitung, karena tersimpan sebagai pilihan class, bukan feat.
- Iron Mind belum menawarkan pilihan save kalau WIS sudah proficient.
- Dadu: Exhaustion belum memengaruhi lemparan, karena levelnya belum disimpan. Spell yang
  hanya naik di level slot tertentu (tag seperti "2,4,6") belum ditambah dadunya.
- Fitur pasif class baru diuji lewat unit test, belum dengan karakter Barbarian atau Monk
  sungguhan.

**Builder**
- Belum ada: isi feat Skilled dan Crafter, invocation yang boleh diambil berkali-kali, feat
  dari Lessons of the First Ones, Pact Boon 2014, pengecekan syarat spell pada invocation.
- Menyimpan karakter masih mengirim langkahnya satu per satu dan menahan layar.
- Login, alamat server, builder, dan raw edit belum bisa diklik dengan mouse.

**Lain-lain**
- Hitungan limited use disimpan di server kalau server punya `GET /characters/{id}/resources`.
  Dengan server yang lebih lama, selain Lay on Hands dan Channel Divinity hitungannya tetap di
  komputer. Angka lama di komputer pindah ke server saat fitur itu dipakai lagi.
- Export PDF belum dicoba dengan karakter dari server asli, dan hurufnya hanya Eropa Barat.
- Tampilan dan dadu belum dicoba orang di layar Windows atau Mac asli. Programnya tidak
  ditandatangani.
- `dice_stay_on_the_screen_and_off_the_result` kadang gagal karena lemparan acak
  (terukur 2 dari 40 kali). Jalankan ulang tes itu sebelum menyalahkan perubahanmu.

## Keputusan pemilik

Jangan diubah atau ditawarkan ulang tanpa diminta.

| Keputusan | Alasan atau catatan |
|---|---|
| CLI tidak bertema; tampilannya tetap, dengan mouse dan animasi | Tema hanya untuk Android |
| Tidak ada animasi saat pindah menu, tab, atau layar | Sudah dicoba, lalu diminta dihapus |
| Tab Actions ringkas: attack, aksi, bonus, reaksi, lain-lain | Mengikuti D&D Beyond |
| Dadu wajib 3D dan menampilkan hitungan lengkap, "17 + 3 = 20" | |
| Dadu memakai Bevy tanpa meja, bergulir di atas seluruh aplikasi | Versi bermeja terlalu berat |
| d100 adalah dua d10 | d100 sebagai kubus dianggap salah |
| INT untuk AC Tactician dipakai hanya kalau lebih tinggi dari DEX | |
| Nama perintah hanya `cli-adventure-sheet` | Nama dengan garis bawah tetap untuk repo, arsip, dan format impor |
| Lisensi MIT OR Apache-2.0 | 0.10.x tetap AGPL, 0.9.0 ke bawah BSL |
| Logic D&D dipisah ke `crates/core` | Supaya dipakai aplikasi lain |

## Jebakan

- **Cache:** daftar dan sheet tampil dari cache dulu. Sampai server menjawab, tombol yang
  mengubah karakter ditolak supaya data lama tidak menimpa data baru.
- **Compendium:** diunduh ulang sekali sehari. Setelah data di backend berubah, tekan `R` di
  daftar karakter, juga supaya builder memakai data baru.
- **Preview progression:** server mengirim semua level dan CLI menghitung statusnya di
  `at_level` (`crates/core/src/builder/reference.rs`). Keduanya harus berubah bersama.
- **Dadu:** Bevy jalan di proses kedua dan ditutup 20 detik setelah roll terakhir. Itu yang
  mengembalikan RAM; menutup Bevy di proses yang sama hanya mengembalikan separuhnya.
- **Mouse:** layar mencatat area klik di `app.mouse` saat digambar, dan klik menekan tombol
  keyboard yang sama.
- **Animasi:** `src/ui/fx.rs` membandingkan keadaan antar frame lalu mengubah buffer yang
  sudah jadi, jadi layar baru tidak perlu tahu soal animasi.
- **Windows:** event tombol dilepas harus diabaikan, kalau tidak setiap ketikan jadi dobel.
- **Dua format JSON:** format impor (`I`) tidak sama dengan format export untuk meja virtual
  (`x` lalu `j`), dan keduanya tidak saling bisa dibuka.
- **Server tidur:** hosting gratis bisa menjawab 429 atau 502 berisi HTML. Pengenalannya ada
  di `crates/core/src/client/trouble.rs`, dan `F5` membangunkan server.
- **Fighting style dan invocation:** tidak ada di manifest progression backend. Slotnya
  dihitung CLI (`builder/class_options.rs`). Fighting style disimpan sebagai feat, invocation
  dan metamagic lewat `/characters/{id}/optional-features`.

## Android

Kodenya hanya ada di branch `feature-android` (`mobile/` dan `crates/dice`), versi 0.1.7,
Dioxus 0.7.10. Pemilik belum memutuskan apakah akan masuk `main`, dan menganggapnya
prototipe.

- PR untuk Android ditujukan ke `feature-android`. Baca `mobile/README.md` di sana.
- Branch itu 41 commit di belakang `main` dan bentrok di 16 file, terutama dadu,
  `combat.rs`, dan `storage.rs`.
- Tema diunduh dari release bertag `android`. Release itu belum berisi APK, karena secret
  `ANDROID_KEY` dan `ANDROID_KEY_PASSWORD` belum dipasang di repo saat terakhir dicek
  (25 Des). Hanya pemilik yang memegang kuncinya.
- APK harus selalu ditandatangani dengan kunci yang sama, kalau tidak aplikasi tidak bisa
  di-update. Beri nama APK dengan nomor versi saja.
- Tunjukkan perubahan tampilan lewat gambar atau rekaman dulu, baru gabungkan beberapa
  perubahan ke satu APK.
- Jangan mengganti lisensi atau pindah dari WebView sampai diminta.
- Jebakan Dioxus: pakai `initial_value` untuk input, simpan `keep.pro`, dan jangan biarkan
  tombol kembali menghancurkan activity
  ([issue 6303](https://github.com/DioxusLabs/dioxus/issues/6303)).
- Lihat gambar dari emulator sebelum mengirim APK. Angka dadu pernah hilang di WebView
  walau di komputer benar.
