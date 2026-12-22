# AGENT.md — POS App (Tauri, Offline Desktop)

Dokumen ini adalah panduan utama untuk AI agent yang melanjutkan project ini.
Baca seluruhnya sebelum mengubah kode. Perbarui bagian **Status Pengerjaan** dan **Changelog** setiap selesai satu tahap.

---

## 1. Ringkasan Project

Aplikasi **POS (Point of Sale) desktop** berbasis **Tauri v2** yang berjalan **sepenuhnya offline** di Windows.
Tidak ada server terpisah: frontend (React) memanggil backend Rust lewat `invoke`, dan Rust membaca/menulis ke **SQLite** lokal.

Tujuan utama:
- Ringan (RAM kecil, installer kecil, startup cepat).
- Tampilan bagus dan modern.
- Tetap berfungsi penuh tanpa internet.
- Data aman (uang dan stok tidak boleh salah hitung).

- Nama project: `POS_App` (package `pos_app`)
- Identifier: `com.fallen.pos_app`
- Lokasi project: `D:\Learning\Project\POS_App`
- Lokasi database saat runtime: `%APPDATA%\com.fallen.pos_app\pos.db`
- OS pengembangan: **Windows** (perintah shell memakai CMD/PowerShell, bukan bash)
- Package manager: **pnpm**

---

## 2. Tech Stack

| Lapisan | Teknologi |
|---|---|
| Shell desktop | Tauri v2 |
| Frontend | React + TypeScript + Vite |
| Styling | Tailwind CSS v4 (`@tailwindcss/vite`) |
| Komponen UI | shadcn/ui (sudah di-init) + lucide-react |
| Data fetching/cache | TanStack Query |
| State lokal (UI/keranjang) | Zustand |
| List besar | TanStack Virtual |
| Validasi frontend | Zod |
| Backend | Rust (Tauri command) |
| Database | SQLite via `sqlx` (runtime-tokio, sqlite, migrate) |
| Error Rust | `thiserror` |
| ID | `uuid` v4 (disimpan sebagai TEXT) |

Belum dipasang (pasang hanya saat dibutuhkan): router (`@tanstack/react-router` atau `react-router`), `@fontsource-variable/inter`, plugin updater/store, crate printer (`escpos`), ESLint/Prettier.

---

## 3. Struktur Folder

### Kondisi sekarang

```
POS_App/
├─ package.json
├─ vite.config.ts            # plugin react + tailwind, alias "@" -> ./src
├─ tsconfig.json             # paths "@/*"; TIDAK memakai baseUrl (deprecated di TS 6)
├─ src/
│  ├─ main.tsx               # QueryClientProvider + import styles/globals.css
│  ├─ App.tsx                # halaman TES sementara (list/tambah/hapus produk)
│  ├─ styles/globals.css     # @import "tailwindcss" (+ token shadcn)
│  ├─ components/ui/         # komponen hasil shadcn (bertambah sesuai kebutuhan)
│  ├─ lib/utils.ts           # helper shadcn (cn)
│  └─ features/
│     └─ products/
│        └─ api.ts           # wrapper invoke() bertipe untuk produk
└─ src-tauri/
   ├─ Cargo.toml
   ├─ build.rs               # rerun-if-changed=migrations
   ├─ tauri.conf.json
   ├─ migrations/
   │  └─ 0001_init.sql       # categories, products, transactions, transaction_items
   └─ src/
      ├─ main.rs
      ├─ lib.rs              # setup: init DB, manage(AppState), daftar command
      ├─ error.rs            # AppError + AppResult (serialize ke string untuk FE)
      ├─ state.rs            # AppState { db: SqlitePool }
      ├─ db/mod.rs           # init pool + PRAGMA + jalankan migrasi
      ├─ models/
      │  ├─ mod.rs
      │  └─ product.rs       # Product, NewProduct
      └─ commands/
         ├─ mod.rs
         └─ products.rs      # list_products, create_product, delete_product (soft delete)
```

### Target struktur (arahkan pengembangan ke sini)

```
src/
├─ app/                      # router.tsx, providers.tsx, layout
├─ features/
│  ├─ pos/                   # layar kasir: components/, hooks/, store.ts, api.ts
│  ├─ products/
│  ├─ customers/
│  ├─ transactions/
│  ├─ reports/
│  └─ settings/              # toko, pajak, printer
├─ components/ui/            # shadcn
├─ components/layout/
├─ lib/                      # money.ts (format Rupiah), tauri.ts, utils.ts
└─ types/
src-tauri/src/
├─ commands/                 # lapisan tipis: validasi input, panggil service
├─ services/                 # logika bisnis (hitung total, stok, diskon, invoice)
├─ repositories/             # query SQL
├─ models/
├─ printing/                 # builder ESC/POS
├─ error.rs
└─ state.rs
```

Catatan: saat ini `commands/products.rs` masih berisi SQL langsung. Itu boleh untuk CRUD sederhana. Saat logika bertambah (transaksi, stok, laporan), pisahkan ke `services/` dan `repositories/` dengan alur `commands -> services -> repositories`.

---

## 4. Status Pengerjaan

### Sudah selesai
- [x] FASE 1 backend foundation: migrasi 0003 menetapkan `inventory_movements`, soft delete kategori, batas nilai, dan trigger integritas.
- [x] Repository untuk category, product, inventory, transaction; service kategori dan validasi produk; transaksi memakai repository/ledger.
- [x] Command kategori CRUD dan produk get/update/stock adjustment/inventory history didaftarkan di Tauri.
- [x] Pengujian SQLite terisolasi untuk migrasi fresh, upgrade 0002→0003, constraint/FK/index, soft delete kategori, stok, dan invoice sequence konkuren.
- [x] FASE 2 category/product/inventory backend — SELESAI (2026-12-21), setelah ditinjau dan dinyatakan selesai oleh pengguna.
- [x] FASE 2 stock opname khusus — movement `stock_opname`, physical stock, selisih, alasan, stok akhir, dan history tercakup tes.
- [x] FASE 2 tes category/product — CRUD, delete, kategori aktif, SKU/barcode, validasi, filter, sorting, dan pagination tercakup.
- [x] FASE 2 tes inventory/transaction — ledger, rollback atomik, low-stock, migrasi, invoice sequence dan race transaksi tercakup; suite akhir 83/83 lulus.
- [x] FASE 2 penutupan — selesai 2026-12-21 atas keputusan pengguna.
- [x] Project Tauri v2 dibuat dengan template **React + TypeScript** (sebelumnya sempat Vanilla, sudah dibuat ulang).
- [x] Tailwind CSS v4 terpasang dan terhubung ke Vite.
- [x] shadcn/ui sudah di-`init` (alias `@` berfungsi).
- [x] Dependency frontend: TanStack Query, TanStack Virtual, Zustand, Zod, lucide-react.
- [x] Fix TypeScript 6: `baseUrl` dihapus dari `tsconfig.json`, `paths` memakai `./src/*`.
- [x] Crate Rust: `sqlx` (sqlite, migrate), `thiserror`, `uuid`.
- [x] SQLite aktif: WAL, `synchronous=NORMAL`, `foreign_keys=ON`, `busy_timeout` 5 detik, pool maks 5 koneksi.
- [x] Migrasi otomatis dijalankan saat aplikasi mulai (`sqlx::migrate!("./migrations")`).
- [x] Skema awal: `categories`, `products`, `transactions`, `transaction_items` beserta index.
- [x] Error handling terpusat (`AppError`, `AppResult`) yang bisa dikirim ke frontend.
- [x] Command produk berjalan: `list_products` (dengan pencarian name/sku/barcode, LIMIT 200), `create_product`, `delete_product` (soft delete).
- [x] Wrapper frontend `features/products/api.ts` dan halaman tes di `App.tsx`.
- [x] Terverifikasi: aplikasi jalan, data produk tetap ada setelah aplikasi ditutup dan dibuka lagi.

### Disarankan tetapi belum dikonfirmasi selesai (cek dulu, kerjakan jika belum)
- [ ] `git init` + commit awal.
- [ ] Profil release di `src-tauri/Cargo.toml` (`opt-level="s"`, `lto=true`, `codegen-units=1`, `panic="abort"`, `strip=true`).
- [ ] Pengaturan jendela di `tauri.conf.json` (title "POS App", 1280x800, minimum 1024x640).
- [ ] Komponen shadcn: `button input dialog table card select tabs badge sonner`.

### Roadmap
1. [x] FASE 1 — Backend foundation.
2. [x] FASE 2 — Category, product, dan inventory menu/porsi restoran (SELESAI 2026-12-21).
3. [ ] FASE 3 — SEDANG DIKERJAKAN; desain disetujui, Langkah 3.1a, 3.1b, 3.2, 3.3, 3.4, 3.5a, dan 3.5b selesai. 3.6a BELUM SELESAI karena konflik kriteria pelepasan meja pada order served. Cakupan: Order Management & Kitchen Workflow; Order terpisah dari Payment.
4. [ ] FASE 4 — Payment, Transaction & Receipt: pembayaran, diskon/pajak/service bila masuk V1, riwayat, struk pelanggan, tiket dapur, cetak ulang.
5. [ ] Security Audit & Final Backend Verification.
6. [ ] FASE 5 — Frontend; tidak dimulai sebelum audit dan verifikasi backend selesai.

---

### Status FASE 3
- [ ] FASE 3 — BELUM SELESAI; desain disetujui, Langkah 3.1a dan 3.1b selesai. `FASE_3_DESAIN.md` menjadi rujukan implementasi.
- [x] 3.1a selesai: migration 0007, model Rust, serta 8 tes schema lulus.
- [x] 3.1b selesai: migration 0008 rebuild ledger untuk movement order; 12 tes schema/ledger lulus.
- [x] 3.2 selesai: CRUD dasar meja, pencarian/filter/sort/pagination, proteksi meja ber-order terbuka, lima command terdaftar, dan tes race 20 putaran lulus.
- [x] 3.3 selesai: create/get/list/open-orders, sequence kode order waktu bisnis lokal, validasi meja, history awal, empat command terdaftar, dan tes race sequence/meja lulus 20 putaran.
- [x] 3.4 selesai: `add_order_item` menyimpan snapshot produk, history item pending, ledger `order_add` dan subtotal dalam satu transaksi terkunci. Tes validasi, stok, rollback, subtotal/ledger, dan tiga race 20 putaran lulus; suite 147/147 lulus. FASE 3 tetap BELUM SELESAI.
- [x] 3.5a selesai: transisi status order maju dengan cascade selektif, validasi served, pembatalan order, restore stok item pending, history atomik, dan penutupan meja. Migration 0009 mengizinkan hanya `order_cancel_restore` mengubah stok produk nonaktif. Dua puluh tes baru mencakup migration dan workflow; suite 167/167 lulus. FASE 3 tetap BELUM SELESAI.
- [x] 3.5b selesai: transisi status item satu langkah, pembatalan item sesuai status, restore stok pending, pengurangan subtotal, history atomik, dan `get_order` memuat history item. Empat tes race item masing-masing lulus 20 putaran. Enam belas tes baru; suite 183/183 lulus, `cargo check` lulus. FASE 3 tetap BELUM SELESAI.
- [ ] 3.6a BELUM SELESAI: implementasi antrean dapur, pemeriksa invariant SQL a–g, tujuh tes antrean, dan tujuh tes siklus hidup tersedia; suite 204/204 lulus dan `cargo check` lulus. Sisa: kriteria “order served melepas meja setelah cancel” bertentangan dengan larangan cancel served dan invariant f yang mewajibkan order non-cancelled memiliki `closed_at IS NULL`. Menunggu keputusan penyelarasan kriteria. 3.6b belum dikerjakan.
- Keputusan V1: zona waktu OS mesin aplikasi adalah zona bisnis untuk tanggal kode order; timestamp tersimpan tetap UTC.
- Keputusan V1: produk boleh dinonaktifkan saat dipakai order terbuka; restore stok melalui `order_cancel_restore` tetap berlaku.
- Keputusan V1: pembatalan item berstatus `served` ditolak.
- Keputusan V1: saat order dibatalkan, subtotal dibekukan pada nilai saat pembatalan dan `line_total` tetap tersimpan. Invarian subtotal terhadap jumlah line item non-cancelled hanya berlaku untuk order yang belum cancelled.

## 5. Rules (WAJIB DIIKUTI)

### 5.1 Arsitektur dan offline
- Semua akses database **hanya lewat Rust**. Frontend tidak boleh punya koneksi DB sendiri.
- Tidak boleh ada ketergantungan internet saat runtime: tidak ada CDN, Google Fonts, atau API eksternal. Font dan aset harus lokal (self-host).
- Tidak menambah server HTTP lokal. Komunikasi FE-BE hanya lewat Tauri `invoke`.
- Jangan menambah dependency berat tanpa alasan kuat. Utamakan yang kecil dan tree-shakable. Hindari moment.js dan lodash penuh (pakai `date-fns` bila perlu).

### 5.2 Database dan uang
- **Uang selalu INTEGER** (rupiah utuh, tipe `i64` di Rust, `number` di TS). Dilarang memakai float/REAL untuk uang.
- **Migrasi tidak boleh diedit setelah dipakai di database nyata. Sebelum rilis pertama, perbaikan migrasi hanya boleh dengan persetujuan pengguna dan database development direset.** Perubahan skema setelah migrasi dipakai pada database nyata selalu lewat file migrasi baru.
- ID memakai UUID (TEXT). Waktu disimpan sebagai TEXT ISO 8601 UTC.
- Penghapusan data master (produk, pelanggan) memakai **soft delete** (`is_active = 0`), supaya riwayat transaksi tidak rusak.
- Operasi yang mengubah beberapa tabel sekaligus (transaksi + item + stok) **wajib dalam satu SQL transaction** (`pool.begin()` ... `commit()`). Jika gagal, rollback total.
- Beri index pada kolom yang sering dicari/difilter. Jangan memuat seluruh tabel ke memori; gunakan `LIMIT`, pagination, atau query pencarian.
- Pakai query berparameter (`.bind(...)`). Dilarang menyusun SQL dengan string concatenation dari input pengguna.
- Gunakan `sqlx::query` / `query_as` runtime (bukan makro `query!`) agar build tidak butuh `DATABASE_URL`.

### 5.3 Rust
- Setiap command yang menyentuh DB harus `async` dan mengembalikan `AppResult<T>`.
- Dilarang `unwrap()` / `expect()` pada jalur runtime (boleh hanya di bootstrap yang memang fatal). Gunakan `?` dan `AppError`.
- Tambah varian `AppError` baru bila perlu, jangan mengembalikan `String` mentah.
- Pesan error untuk pengguna ditulis dalam **Bahasa Indonesia** dan tidak membocorkan detail teknis berlebihan.
- Validasi input di Rust (jangan hanya percaya validasi frontend): trim string, harga/stok tidak negatif, field wajib tidak kosong.
- Struct yang dikirim ke FE memakai `#[serde(rename_all = "camelCase")]`. Argumen command menggunakan snake_case di Rust dan camelCase/nama sama di sisi `invoke` sesuai aturan Tauri.
- Setiap command baru harus didaftarkan di `generate_handler!` pada `lib.rs` dan modul didaftarkan di `commands/mod.rs`.
- Jaga permission Tauri tetap minimal di `capabilities/default.json`. Jangan membuka akses filesystem luas tanpa kebutuhan jelas.

### 5.4 Frontend
- Gunakan alias `@/` untuk import dari `src`. Jangan menambahkan `baseUrl` ke `tsconfig.json`.
- Semua pemanggilan `invoke` dibungkus di `features/<fitur>/api.ts` dengan tipe yang jelas. Komponen tidak memanggil `invoke` langsung.
- Data dari backend dikelola dengan **TanStack Query** (query + mutation + invalidate). State UI/keranjang memakai **Zustand**. Hindari menyalin data server ke state lokal tanpa alasan.
- Daftar panjang (produk, riwayat) wajib divirtualisasi dengan TanStack Virtual. Input pencarian memakai debounce.
- Format uang lewat satu helper (`lib/money.ts`, `Intl.NumberFormat("id-ID", {style:"currency", currency:"IDR", maximumFractionDigits:0})`). Jangan memformat manual di banyak tempat.
- TypeScript `strict` aktif. Jangan memakai `any`.
- Komponen dipecah per fitur di `features/*`. Komponen generik masuk ke `components/`.

### 5.5 UI/UX
- Gaya: bersih, modern, konsisten. Gunakan shadcn/ui dan token warna/radius dari `globals.css`. Dukung mode terang dan gelap.
- Target sentuh/klik besar (minimal 44px) pada layar kasir. Dukung **shortcut keyboard** dan **scanner barcode** (scanner bertindak sebagai keyboard: tangkap input cepat berakhiran Enter).
- Layar kasir harus terasa instan: hindari animasi berat dan re-render besar.
- Tampilkan umpan balik jelas (toast/sonner) untuk sukses dan gagal. Pesan dalam Bahasa Indonesia.
- Layout minimal 1024x640 harus tetap rapi.

### 5.6 Performa
- Profil release Rust sudah/harus memakai optimasi ukuran (lihat bagian 4).
- Hindari re-render berlebihan: pecah komponen, gunakan selector Zustand yang sempit, `useMemo`/`useCallback` hanya bila terukur perlu.
- Jangan memblokir UI: pekerjaan berat dilakukan di Rust secara async.

### 5.7 Cara bekerja
- Kerjakan **satu tahap kecil per iterasi**, pastikan jalan, baru lanjut.
- Sebelum menyatakan selesai, jalankan pemeriksaan (CMD, dari root project):
  - `pnpm build` (menjalankan `tsc` lalu `vite build`)
  - `cd src-tauri && cargo check` (dan `cargo clippy` bila tersedia), lalu `cd ..`
  - `pnpm tauri dev` untuk uji manual fitur yang diubah
- Perubahan kode diserahkan sebagai **file lengkap** (isi penuh file, lengkap dengan path-nya), bukan potongan yang harus disisipkan manual.
- Jangan membuat ulang atau menimpa file/folder yang sudah ada tanpa memeriksanya dulu.
- Jika ada keputusan yang belum jelas (lihat bagian 7), **tanyakan ke pengguna**, jangan menebak.
- Setelah selesai satu tahap: centang di **Status Pengerjaan** dan tambahkan baris di **Changelog**.
- Jangan commit/push tanpa diminta. Jangan menyimpan rahasia (kunci, kredensial) di repo.
- Dilarang menandai fase/tugas "selesai" di AGENT.md sebelum seluruh kriteria penerimaannya terpenuhi dan hasil perintah verifikasi (cargo test, cargo check, git diff --check) ditampilkan sebagai bukti. Jika ada yang belum, tulis "BELUM SELESAI" beserta daftar sisanya.
- Dilarang memulai fase berikutnya sebelum fase sebelumnya disetujui pengguna.

### 5.8 Perintah (Windows)
```cmd
:: install dependency frontend
pnpm install
:: jalankan mode dev
pnpm tauri dev
:: build installer (hasil di src-tauri\target\release\bundle\)
pnpm tauri build
:: tambah komponen shadcn
pnpm dlx shadcn@latest add <nama-komponen>
:: tambah crate Rust
cd src-tauri && cargo add <crate> && cd ..
```
Catatan: build Rust pertama lama (compile SQLite dan dependency). Jangan taruh project di dalam OneDrive; kecualikan folder `target` dari scan antivirus bila build lambat.

---

## 6. Tugas FASE 2: Category, Product & Menu Inventory

Selesaikan CRUD kategori/produk, search/filter/pagination, inventory movement stok menu/porsi, low-stock, dan stock opname khusus beserta tes SQLite terisolasi. Scope restoran V1 tidak mencakup bahan baku, resep/BOM, supplier, atau food costing.

Spesifikasi:
- Input (camelCase dari FE): daftar item (`productId`, `qty`), `discount` (integer, default 0), `paid` (integer), `paymentMethod` (default `"cash"`).
- Semua dalam **satu SQL transaction**:
  1. Ambil harga dan nama produk dari DB (jangan percaya harga dari frontend).
  2. Validasi: keranjang tidak kosong, `qty > 0`, produk aktif, `discount >= 0`, `paid >= total`.
  3. Hitung `subtotal`, `total = subtotal - discount`, `change_amount = paid - total` di Rust.
  4. Buat `invoice_no` unik (usulan format `INV-YYYYMMDD-0001`, urut per hari).
  5. Insert ke `transactions` dan `transaction_items` (simpan `product_name` dan `price` sebagai snapshot saat transaksi).
  6. Kurangi `products.stock` sesuai qty.
  7. Commit. Bila ada kegagalan di langkah mana pun, rollback seluruhnya.
- Output: data transaksi lengkap beserta item-itemnya (untuk struk).
- Tambahan: `list_transactions` (pagination, filter tanggal) dan `get_transaction(id)`.
- Buat model baru di `models/transaction.rs`, logika di `services/transaction.rs`, query di `repositories/`, command di `commands/transactions.rs`, wrapper di `features/transactions/api.ts`.

---

## 7. Keputusan Terbuka

- Pajak/service charge dan diskon diputuskan sebelum FASE 4.
- Jenis printer dan lebar kertas diputuskan sebelum implementasi cetak FASE 4.
- Login/role, multi-terminal, serta member/poin belum termasuk scope V1 yang disetujui.

---

## 8. Catatan Penting dan Jebakan Umum

- `error[E0583] file not found for module` berarti file `.rs` yang dideklarasikan di `mod.rs` belum ada atau salah nama/lokasi. Pastikan struktur di bagian 3 persis.
- Jika muncul error `tauri_plugin_opener` tidak ditemukan, hapus `.plugin(tauri_plugin_opener::init())` di `lib.rs`.
- TypeScript 6 menandai `baseUrl` deprecated. Jangan menambahkannya kembali.
- SKU/barcode memiliki unique index (parsial, hanya jika tidak NULL). Duplikat akan memunculkan error DB. Idealnya pesannya diterjemahkan menjadi pesan ramah ("SKU sudah dipakai").
- Data transaksi lama harus tetap valid walau produk diubah/dihapus: itu sebabnya item transaksi menyimpan snapshot `product_name` dan `price`, dan produk memakai soft delete.
- Backup database = menyalin `pos.db` (aman dilakukan dengan `VACUUM INTO` atau saat tidak ada tulis). Sediakan fitur backup sebelum rilis.

---

## Catatan untuk Security Audit

- Tinjau 7 warning `cargo clippy`: `too_many_arguments` pada `commands/products.rs`, `repositories/product.rs`, `repositories/transaction.rs`, `services/product.rs`; `collapsible_if` pada `error.rs` dan `services/transaction.rs`; `manual_range_contains` pada `services/product.rs`.
- Tinjau pemindahan pemetaan `NotFound` untuk `get_product` dari command ke service agar aturan error tidak tinggal di lapisan command.
- Tinjau aturan hapus kategori: kategori tetap ditolak untuk dihapus jika direferensikan produk nonaktif.
- Tinjau warning line ending LF/CRLF; usulkan `.gitattributes` agar perilaku konsisten.

## 9. Changelog

- 2026-12-20: Setup awal selesai (Tauri v2 + React + TS, Tailwind v4, shadcn init, SQLite dengan migrasi, CRUD produk dasar, error handling terpusat). Dokumen ini dibuat.
- 2026-12-21: FASE 1 backend foundation selesai. Ditambahkan migrasi 0003, repository/service kategori dan produk, inventory ledger atomik, test migrasi dan invoice concurrency. Commands: create/list/get/update/delete_category; list/create/get/update/delete_product; adjust_stock; inventory_history; create/list/get_transaction. Metode pembayaran yang didukung tetap cash, qris, transfer, card sesuai implementasi saat ini. Belum selesai: list product pagination/category filter/low-stock API; validasi tanggal kalender dan pencarian transaksi invoice; FASE 2 belum dimulai.
- 2026-12-21: Koreksi status FASE 2 menjadi BELUM SELESAI. Inventory restoran V1 berarti stok menu/porsi; stock opname khusus masih harus diselesaikan. FASE 3 dan frontend belum dimulai.
- 2026-12-21: FASE 2 Tugas A stock opname selesai. Migration 0006 rebuilds `inventory_movements` untuk mengizinkan `stock_opname`, mempertahankan ledger lama dan memulihkan index/triggers. Selisih nol tetap dicatat agar ada audit count meski stok tidak berubah. Tes opname positif/negatif/nol, validasi input, ledger, rollback, dan upgrade lolos; cargo test 5/5, cargo check dan clippy lulus; FASE 2 keseluruhan tetap BELUM SELESAI.
- 2026-12-21: FASE 2 Bagian B irisan 1 selesai (category/product tests). `list_products` lama ditandai deprecated; gunakan `query_products` untuk pagination/filter. Verifikasi irisan: cargo test 14/14 lulus. Bagian B irisan 2–3 belum dikerjakan; FASE 2 tetap BELUM SELESAI. Warning clippy yang ada dicadangkan untuk Security Audit.
- 2026-12-21: Dengan persetujuan pengguna dan sebelum rilis pertama, migration 0003 diperbaiki agar upgrade database berisi data lolos SQLite: `categories.updated_at` ditambahkan dengan default konstan lalu di-backfill dari `created_at`. Repository create kategori mengisi `updated_at` saat ini secara eksplisit. FASE 2 tetap BELUM SELESAI.
- 2026-12-21: Rekonstruksi tes dimulai kembali pada `repositories/tests/`. Langkah 1 BELUM SELESAI: tes upgrade dengan data lama menemukan migration 0003 gagal di SQLite saat tabel `categories` berisi baris (`Cannot add a column with non-constant default`). Kode produksi/migrasi tidak diubah; pekerjaan dihentikan untuk peninjauan bug.
- 2026-12-21: Koreksi catatan rekonstruksi: Langkah 1 diterima setelah migration 0003 diperbaiki. LANGKAH 2 selesai untuk tes category/product, total suite 35 tes lulus; inventory/transaction masih terbuka dan FASE 2 tetap BELUM SELESAI.
- 2026-12-21: LANGKAH 3a inventory selesai: 23 tes baru; suite 58 lulus dan 1 di-ignore. Ditemukan bug low-stock query yang memasukkan produk nonaktif jika status tidak difilter; tes reproduksi ditandai ignore. Rollback dibuktikan dengan trigger abort pada insert movement. Tes transaction masih terbuka; FASE 2 tetap BELUM SELESAI.
- 2026-12-21: Low-stock diperbaiki: saat `low_stock=true` dan status tidak diberikan, hanya produk aktif yang lolos; filter status eksplisit dan query low-stock=false tidak berubah. LANGKAH 3b transaction: 17 tes baru, suite 77 lulus dan 1 di-ignore karena tanggal kalender mustahil diterima validator format. Checkout/stock-opname race serta invoice concurrency masing-masing diulang 20 kali tanpa gagal. `transaction_sequence_lock` dipakai checkout dan opname; stock in/out tidak memakainya. FASE 2 tetap BELUM SELESAI.
- 2026-12-21: Penutupan FASE 2 dipersiapkan. Validasi tanggal transaksi kini menolak tanggal kalender mustahil dan menangani tahun kabisat. Stock in, stock out, dan adjustment kini mengambil `transaction_sequence_lock` sebelum perubahan. Tiga race test masing-masing lulus 20 pengulangan eksternal. Suite akhir 83/83 lulus; FASE 2 SIAP DITINJAU, bukan selesai.
- 2026-12-21: Pengguna meninjau dan menyatakan FASE 2 SELESAI. FASE 3 berstatus BELUM DIMULAI, menunggu keputusan desain.
- 2026-12-21: Desain FASE 3 disetujui. Dicatat keputusan zona bisnis mengikuti zona waktu OS, item served tidak dapat dibatalkan, dan subtotal order cancelled dibekukan saat pembatalan. Langkah 3.1a dimulai; FASE 3 tetap BELUM SELESAI.
- 2026-12-21: Langkah 3.1a selesai. Migration 0007 menambahkan enam tabel order/meja, index termasuk unique partial satu order terbuka per meja, dan trigger immutable untuk kedua history. Model Rust dengan serde camelCase dan konversi enum aman ditambahkan. Delapan tes schema termasuk upgrade 0002→0007 menjaga data lama dan membuktikan schema/data `inventory_movements` tidak berubah. Suite 91/91 lulus; 3.1b belum dimulai dan FASE 3 tetap BELUM SELESAI.
- 2026-12-21: Langkah 3.1b selesai. Migration 0008 rebuild `inventory_movements`, menambahkan `order_add`/`order_cancel_restore`, FK order dan item, aturan tanda/keberadaan FK, indeks order, dan unique partial restore per item. Empat trigger lama dipasang kembali. Dua belas tes mencakup upgrade dengan enam movement type lama yang identik sebelum/sesudah, index/trigger, FK, delta, immutability, dan rantai ledger. Suite 103/103 lulus; FASE 3 tetap BELUM SELESAI.
- 2026-12-21: Langkah 3.2 selesai. Ditambahkan alur repository→service→command untuk dining tables, `hasOpenOrder`, label trim/unik case-insensitive, status aktif, pencarian/filter/sorting allowlist/pagination, dan serialisasi write lewat `transaction_sequence_lock`. Lima command meja didaftarkan. Empat belas tes baru lulus termasuk balapan deactivation vs create-open-order selama 20 putaran; suite 117/117 lulus. FASE 3 tetap BELUM SELESAI.
- 2026-12-21: Langkah 3.3 selesai. Ditambahkan create/get/list/list-open untuk order dasar, sequence `ORD-YYYYMMDD-NNN` berbasis tanggal lokal OS dan timestamp UTC, validasi dine-in/takeaway/meja, history awal atomik, filter tanggal bisnis berdasarkan tanggal di `order_code`, dan empat command order. Validator kalender transaksi dipakai bersama. Enam belas tes baru lulus; suite 133/133 lulus, termasuk 20 ronde sequence dengan 20 create paralel dan 20 ronde konflik meja satu pemenang. FASE 3 tetap BELUM SELESAI.
- 2026-12-21: Langkah 3.4 selesai. `add_order_item` mengambil snapshot nama/harga dari database, memvalidasi qty/catatan/stok, lalu dalam transaksi dengan `transaction_sequence_lock` menulis order item, history `NULL → pending`, movement `order_add`, dan subtotal dengan checked arithmetic. Empat belas tes baru lulus; suite 147/147 lulus, termasuk 20 ronde masing-masing untuk perebutan stok terakhir, balapan checkout, dan balapan stock out. FASE 3 tetap BELUM SELESAI.
- 2026-12-21: Keputusan pengguna menetapkan produk boleh dinonaktifkan saat masih dipakai order terbuka; `order_cancel_restore` harus tetap memulihkan stok.
- 2026-12-21: Migration 0009 mengganti hanya trigger `inventory_movements_apply_insert`; syarat aktif dilonggarkan hanya untuk `order_cancel_restore`. Enam tes migration membuktikan upgrade/data ledger, trigger/index, tipe movement produk nonaktif, dan FK.
- 2026-12-21: Langkah 3.5a selesai. Ditambahkan `transition_order_status` dan `cancel_order`, history status order/item di `get_order`, cascade satu langkah, guard menuju served, pembatalan dengan alasan sesuai status, restore item pending, serta transaksi terkunci. Empat belas tes workflow termasuk tiga race 20 putaran lulus; total suite 167/167. FASE 3 tetap BELUM SELESAI.
- 2026-12-22: Langkah 3.5b selesai. `transition_order_item_status` dan `cancel_order_item` memakai alur command → service → repository, transaksi terkunci, history item, subtotal, dan ledger restore atomik. Enam belas tes workflow mencakup validasi, rollback, invarian, item pada order served, serta empat race masing-masing 20 putaran; suite 183/183 dan `cargo check` lulus. FASE 3 tetap BELUM SELESAI.
- 2026-12-22: Implementasi 3.6a dikerjakan tanpa migrasi. `list_kitchen_queue` didaftarkan; pemeriksa SQL invariant a–g ditambah beserta tes deteksi pelanggaran; tujuh tes antrean dan tujuh tes siklus hidup ditambah. Suite 204/204 dan `cargo check` lulus. 3.6a tetap BELUM SELESAI karena kriteria meja served/cancel bertentangan dengan aturan cancel served dan invariant f; 3.6b tidak dimulai.
