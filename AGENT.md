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
3. [x] FASE 3 — SELESAI (2026-12-22), dinyatakan selesai oleh pengguna setelah peninjauan. Langkah 3.1a–3.6b selesai dan bukti ada di tabel kriteria FASE 3 di bawah. Order served yang belum dibayar tetap menempati meja; cancel dari served ditolak; cancel sebelum served atau checkout FASE 4 yang mengisi `closed_at` melepas meja. Cakupan: Order Management & Kitchen Workflow; Order terpisah dari Payment.
4. [ ] FASE 4 — SEDANG DIIMPLEMENTASIKAN (subfase 4.1–4.5b selesai; 4.6 siap ditinjau; belum selesai). Rancangan ada di `FASE_4_DESAIN.md`.
5. [ ] Security Audit & Final Backend Verification.
6. [ ] FASE 5 — Frontend; tidak dimulai sebelum audit dan verifikasi backend selesai.

---

### Status FASE 3
- [x] FASE 3 — SELESAI (2026-12-22), setelah pengguna meninjau laporan penutupan dan menyatakan fase selesai. Desain final ada di `FASE_3_DESAIN.md`.
- FASE 4 — SEDANG DIIMPLEMENTASIKAN (4.1–4.5b selesai; 4.6 siap ditinjau; FASE 4 tetap BELUM SELESAI).
  - [x] 4.1 selesai (`92c9d49`): migrasi `0010_phase4_payment_schema.sql`, model `StoreSettings`/`Discount`/penyesuaian `Transaction`, pengikatan `transaction_id` pada `sale` legacy.
  - [x] 4.2 selesai (`c7b782d`): pengaturan toko & diskon master + guard otorisasi internal V1 (bukan autentikasi nyata).
  - [x] 4.3 selesai (`ec5900c`): fungsi murni `calculate_order_totals`, `preview_order_payment`, `list_selectable_discounts`, util `services::date::validate_date`.
  - [x] 4.4 selesai (`f46c66e`): `pay_order` atomik ber-lock, invoice tanggal lokal, snapshot struk JSON (`receipt_text` NULL sampai 4.7a), tanpa movement stok.
  - [x] 4.5 & 4.5b selesai (`023251d`, `0776836`): migrasi `0011_order_closure_history.sql`, `close_order_unpaid` (semua item aktif wajib `served`, 0 item aktif diperbolehkan), append-only trigger, invariant h.
  - [ ] 4.6 siap ditinjau: `get_transaction`/`list_transactions` diperluas (baca legacy + order, filter tanggal lokal via rentang UTC `[awal, akhir)`, `source`, `payment_method`, pencarian invoice ter-escape, `total_count`), plus `get_order_payment(order_id)`.
- [x] 3.1a selesai: migration 0007, model Rust, serta 8 tes schema lulus.
- [x] 3.1b selesai: migration 0008 rebuild ledger untuk movement order; 12 tes schema/ledger lulus.
- [x] 3.2 selesai: CRUD dasar meja, pencarian/filter/sort/pagination, proteksi meja ber-order terbuka, lima command terdaftar, dan tes race 20 putaran lulus.
- [x] 3.3 selesai: create/get/list/open-orders, sequence kode order waktu bisnis lokal, validasi meja, history awal, empat command terdaftar, dan tes race sequence/meja lulus 20 putaran.
- [x] 3.4 selesai: `add_order_item` menyimpan snapshot produk, history item pending, ledger `order_add` dan subtotal dalam satu transaksi terkunci. Tes validasi, stok, rollback, subtotal/ledger, dan tiga race 20 putaran lulus; suite 147/147 lulus. FASE 3 tetap BELUM SELESAI.
- [x] 3.5a selesai: transisi status order maju dengan cascade selektif, validasi served, pembatalan order, restore stok item pending, history atomik, dan penutupan meja. Migration 0009 mengizinkan hanya `order_cancel_restore` mengubah stok produk nonaktif. Dua puluh tes baru mencakup migration dan workflow; suite 167/167 lulus. FASE 3 tetap BELUM SELESAI.
- [x] 3.5b selesai: transisi status item satu langkah, pembatalan item sesuai status, restore stok pending, pengurangan subtotal, history atomik, dan `get_order` memuat history item. Empat tes race item masing-masing lulus 20 putaran. Enam belas tes baru; suite 183/183 lulus, `cargo check` lulus. FASE 3 tetap BELUM SELESAI.
- [x] 3.6a selesai dan diterima pengguna: antrean dapur, pemeriksa invariant SQL a–g, tujuh tes antrean, tujuh tes checker, tujuh tes siklus hidup. Order served belum dibayar tetap menempati meja; cancel dari served ditolak; meja dilepas oleh cancel sebelum served atau checkout FASE 4 melalui `closed_at`.
- [x] 3.6b selesai: stress campuran deterministik lima seed × tiga putaran × delapan task × 30 operasi, dengan pemeriksaan seluruh invarian tiap putaran. Suite 205/205 lulus; `cargo check` dan `pnpm build` lulus.
- Keputusan V1: zona waktu OS mesin aplikasi adalah zona bisnis untuk tanggal kode order; timestamp tersimpan tetap UTC.
- Keputusan V1: produk boleh dinonaktifkan saat dipakai order terbuka; restore stok melalui `order_cancel_restore` tetap berlaku.
- Keputusan V1: pembatalan item berstatus `served` ditolak.
- Keputusan V1: saat order dibatalkan, subtotal dibekukan pada nilai saat pembatalan dan `line_total` tetap tersimpan. Invarian subtotal terhadap jumlah line item non-cancelled hanya berlaku untuk order yang belum cancelled.

### Bukti kriteria penutupan FASE 3

| # | Kriteria | Status dan bukti |
|---|---|---|
| 1 | Meja: CRUD, label unik, penjaga order terbuka | Lulus — tes `dining_table_create_*`, `dining_table_update_*`, `dining_table_set_active_*`; test race meja 20 putaran. |
| 2 | Order dine-in/takeaway, kode harian lokal, status/history awal | Lulus — `order_create_dine_in_sets_code_pending_zero_subtotal_and_initial_history`, `order_takeaway_normalizes_optional_customer_name`, `order_sequence_increments_resets_daily_and_keeps_numbers_over_999`. |
| 3 | Item: snapshot, `order_add`, subtotal, catatan, qty 1..999 | Lulus — tes `order_item_add_*`, `order_item_snapshot_survives_later_product_edits`, `order_item_add_validates_quantity_and_normalizes_notes`. |
| 4 | Workflow order: maju, cascade, served, cancel/alasan/restore | Lulus — tes `order_workflow_each_forward_transition_*`, `order_workflow_served_requires_no_pending_or_preparing_items`, `order_workflow_cancel_*`. |
| 5 | Workflow item independen dan cancel | Lulus — tes `order_item_workflow_transition_each_step_*`, `order_item_workflow_late_item_on_served_order_*`, `order_item_workflow_cancel_*`. |
| 6 | Antrean dapur dan daftar order konsisten | Lulus — tujuh tes `kitchen_queue_*` dan `lifecycle_order_queries_and_kitchen_queue_agree_at_each_stage`; command antrean ada di handler. |
| 7 | Satu meja satu order terbuka dan lock serialisasi | Lulus — `one_open_dine_in_order_per_table`, `order_same_table_concurrent_create_has_one_winner_for_twenty_rounds`, serta race order/item dan stress campuran. |
| 8 | Migration 0008/0009, restore tunggal, produk nonaktif | Lulus — tes `inventory_order_*migration*`, `inventory_order_cancel_restore_*`, `order_workflow_cancel_pending_restores_stock_for_inactive_product`, `order_item_workflow_cancel_restore_succeeds_after_product_is_inactive`. |
| 9 | Rollback atomik jalur tulis order | Lulus — tes order create/history, item add/history/ledger, workflow history/restore, item cancel/history/restore memakai trigger abort. |
| 10 | Stress campuran tanpa error internal; invariants bersih | Lulus — `mixed_order_inventory_stress_is_deterministic_and_preserves_invariants`; lima seed, masing-masing tiga putaran, delapan task, 30 operasi/task/putaran (3.600 operasi). Pemeriksa `assert_all_invariants` lulus sesudah setiap putaran. |
| 11 | Tanpa perubahan frontend dan migration 0001–0009 | Lulus — status Git tidak menunjukkan perubahan pada frontend atau `src-tauri/migrations`; `pnpm build` berhasil. |

### Command terdaftar di `tauri::generate_handler!`

| Command | Input selain state | Ringkasan validasi/aturan |
|---|---|---|
| `list_products` | `search?` | Kompatibilitas lama; pencarian dibatasi 200 hasil. |
| `query_products` | `search?`, `category_id?`, `status?`, `page?`, `limit?`, `sort?`, `ascending?`, `low_stock?` | Pagination 1..200; sort allowlist; low-stock tanpa status hanya produk aktif. |
| `get_product_stock` | `id` | Produk harus ada dan aktif. |
| `low_stock_products` | `limit?`, `offset?` | Limit dijepit 1..200, offset minimal 0; threshold inklusif. |
| `stock_in` | `id`, `quantity`, `reason` | Qty positif; alasan trim, wajib, maks 200; transaksi ber-lock dan ledger. |
| `stock_out` | `id`, `quantity`, `reason` | Qty positif dan stok tidak negatif; transaksi ber-lock dan ledger. |
| `create_product` | `input` | Nama wajib; harga/modal/stok/threshold dalam rentang; kategori aktif jika dipilih; stok awal masuk ledger. |
| `get_product` | `id` | Produk harus ada; saat ini mapping NotFound berada di command. |
| `update_product` | `id`, `input` | Nama wajib; harga/modal/threshold tidak negatif; kategori aktif; SKU/barcode dinormalisasi. |
| `adjust_stock` | `id`, `delta`, `reason` | Delta bukan nol; alasan wajib maks 200; ledger mencegah stok negatif. |
| `stock_opname` | `product_id`, `physical_stock`, `reason` | Fisik tidak negatif; alasan wajib maks 200; delta dan ledger atomik. |
| `inventory_history` | `product_id`, `limit?`, `offset?` | Limit/offset dibatasi; hanya movement produk yang diminta. |
| `delete_product` | `id` | Soft delete; produk bersejarah dipertahankan. |
| `create_category` | `input` | Nama trim, wajib, unik. |
| `list_categories` | `include_inactive?` | Default hanya kategori aktif. |
| `query_categories` | `search?`, `status?`, `page?`, `limit?`, `sort?`, `ascending?` | Pagination dan sort allowlist; pencarian/filter status. |
| `get_category` | `id` | Kategori harus ada. |
| `update_category` | `id`, `input` | Nama trim, wajib, unik. |
| `delete_category` | `id` | Ditolak bila masih direferensikan produk aktif maupun nonaktif. |
| `create_dining_table` | `input` | Label trim, wajib, maks 80, unik case-insensitive. |
| `get_dining_table` | `id` | Meja harus ada; hasil menyertakan `has_open_order`. |
| `list_dining_tables` | `search?`, `status?`, `page?`, `limit?`, `sort?`, `ascending?` | Pagination/filter/sort allowlist. |
| `update_dining_table` | `id`, `input` | Label trim, wajib, unik; order terbuka tidak mengubah relasi meja. |
| `set_dining_table_active` | `id`, `is_active` | Meja dengan order terbuka tidak dapat dinonaktifkan. |
| `create_order` | `order_type`, `dining_table_id?`, `customer_name?` | Dine-in wajib meja aktif yang kosong; takeaway tanpa meja; kode tanggal lokal, history awal atomik. |
| `get_order` | `id` | Order harus ada; detail memuat item dan kedua history. |
| `list_orders` | `status?`, `order_type?`, `dining_table_id?`, `from_date?`, `to_date?`, `search?`, `page?`, `limit?`, `sort?`, `ascending?` | Tanggal kalender valid; rentang benar; pagination dan sort allowlist. |
| `list_open_orders` | — | Hanya order non-cancelled dengan `closed_at IS NULL`, FIFO order. |
| `add_order_item` | `order_id`, `product_id`, `qty`, `notes?` | Order terbuka; produk aktif/stok cukup; qty 1..999; snapshot, ledger, subtotal atomik. |
| `transition_order_status` | `order_id`, `to_status` | Satu langkah maju; served ditolak jika item pending/preparing; history/cascade atomik. |
| `cancel_order` | `order_id`, `reason?` | Served/closed ditolak; alasan wajib dari preparing/ready; restore selektif item pending. |
| `transition_order_item_status` | `order_item_id`, `to_status` | Satu langkah maju setelah order meninggalkan pending; item aktif/order terbuka; order header tidak berubah. |
| `cancel_order_item` | `order_item_id`, `reason?` | Pending restore; preparing/ready wajib alasan; served/cancelled ditolak; subtotal/history atomik. |
| `list_kitchen_queue` | `statuses?`, `order_type?`, `dining_table_id?`, `page?`, `limit?`, `sort?`, `ascending?` | Default pending/preparing/ready; served harus diminta; hanya order sudah dikirim dan terbuka; hitungan sebelum pagination. |
| `get_store_settings` | — | Membaca singleton `store_settings` (`id = 1`), termasuk flag `is_configured`. |
| `update_store_settings` | `input` | Melalui guard otorisasi internal (V1 belum autentikasi nyata, tanpa PIN). Nama toko trim wajib maks 100; alamat/footer maks 200; telepon maks 40; tax/service 0..10000 bps; paper_width 58/80/kosong; characters_per_line 16..80/kosong; set `is_configured = 1`. |
| `list_discounts` | `include_inactive?` | Default hanya diskon aktif; urut `is_active DESC, name ASC, id ASC`. |
| `create_discount` | `input` | Melalui guard otorisasi internal. Nama trim wajib maks 100; percent 0..10000 bps; fixed 0..9e15; `valid_from`/`valid_until` kalender valid `YYYY-MM-DD`, `valid_from <= valid_until`. |
| `update_discount` | `id`, `input` | Melalui guard otorisasi internal. Validasi sama dengan create; diskon harus ada. Tidak ada command delete. |
| `set_discount_active` | `id`, `is_active` | Melalui guard otorisasi internal. Aktifkan/nonaktifkan diskon tanpa menghapus histori. |
| `preview_order_payment` | `order_id`, `discount_id?` | Baca-saja tanpa lock tulis; menghitung total dengan tarif/diskon valid hari ini (tanggal lokal OS), melaporkan `is_store_configured`, `can_pay`, dan `blocking_reason`. |
| `list_selectable_discounts` | — | Hanya diskon aktif yang berlaku pada tanggal lokal OS hari ini (`valid_from..valid_until` inklusif). |
| `pay_order` | `order_id`, `discount_id?`, `payment_method`, `paid`, `actor_label?` | Transaksi ber-lock atomik: validasi `is_configured`, order `served` terbuka belum dibayar, semua item aktif `served`, diskon valid, hitung ulang total, invoice lokal, simpan snapshot struk JSON (`receipt_text` NULL sampai 4.7a), tutup `orders.closed_at`, **tanpa** movement stok. |
| `close_order_unpaid` | `order_id`, `reason`, `actor_label?` | Tutup order `served` tanpa bayar (append-only `order_closure_history`, set `orders.closed_at`/`close_reason`), alasan trim 1..200, `actor_label` trim maks 50; semua item aktif (bila ada) wajib `served`, tanpa transaksi/movement/restore stok. |
| `create_transaction` | `input` | Keranjang tak kosong; qty positif; produk aktif/stok cukup; discount/paid/payment divalidasi; stok lewat `sale`. |
| `get_transaction` | `id` | Transaksi harus ada (lookup `id` atau `invoice_no`); mengembalikan header lengkap + snapshot diskon/service/pajak/`order_code`/`table_label`/`receipt_snapshot_json` + item (`order_item_id`). Baris legacy tetap terbaca. |
| `get_order_payment` | `order_id` | Order tidak ada → `NotFound`; order tanpa pembayaran (termasuk closed tanpa bayar) → `None`; sudah dibayar → detail sama dengan `get_transaction`. |
| `list_transactions` | `filter?` | Baca-saja tanpa lock tulis; filter opsional tanggal lokal inklusif (`from_date`/`to_date` dikonversi ke rentang UTC `[awal, akhir)` tanpa membungkus kolom `created_at`), `source`, `payment_method`, pencarian invoice (`LIKE` aman), urutan `created_at DESC, id DESC`, pagination `limit` (1..200, default 50) & `offset` (>= 0), serta `total_count`. |

Total 48 command terdaftar. Command DB async mengembalikan `AppResult<T>`.

> **Catatan Security Audit:** Guard internal `services::settings::authorize_owner_settings(&state)` pada V1 masih mengizinkan semua pemanggilan dan **BUKAN autentikasi nyata**. Command pengaturan toko dan diskon master tidak menerima argumen PIN; implementasi sesi PIN pemilik ditunda ke tahap Security Audit agar kontrak command tidak berubah.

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

- `cargo clippy` saat penutupan: **16 warning, 0 error**. Tujuh warning yang sudah tercatat lama: `too_many_arguments` di commands/products, repositories/product, repositories/transaction, services/product; `collapsible_if` di error dan services/transaction; `manual_range_contains` di services/product. Sembilan tambahan yang sudah ada pada kode fase 3: lima di list order (`commands/orders`, `repositories/order::page`, `services/order::list`) dan `repositories/order::get_in_transaction` (`explicit_auto_deref`); empat dari queue baru (`too_many_arguments` pada command/repository/service kitchen dan `manual_contains` pada service). Tidak ada warning baru dari stress test. Jangan rapikan warning sebelum audit.
- Pemetaan NotFound `get_product` masih dilakukan di lapisan command; unit test service/repository belum menguji kontrak error command Tauri tersebut.
- Git melaporkan LF akan dikonversi ke CRLF untuk sejumlah file Rust. Tinjau dan usulkan `.gitattributes` pada perubahan terpisah; `.gitignore` tidak diubah.
- Tanggal kode order menggunakan zona waktu OS melalui SQLite `localtime`; perbedaan setting jam/zona antar mesin dan laporan lintas tengah malam perlu dipertimbangkan.
- `transaction_sequence_lock` adalah lock global SQLite. Ia menjaga urutan dan konsistensi, tetapi membatasi throughput jika kelak ada banyak terminal/penulis.
- Tidak ada autentikasi/peran; command Tauri saat ini menganggap pengguna desktop lokal tepercaya. Tentukan kontrol akses sebelum fitur multi-user/remote.
- Antrean dapur tidak push realtime. UI fase berikutnya harus polling/invalidate query untuk melihat item baru dan perubahan status.
- Penghapusan kategori ditolak selama masih direferensikan produk nonaktif; tinjau apakah aturan retensi ini sesuai kebutuhan operasional.
- Stress test menganggap Validation/NotFound sebagai kegagalan bisnis yang wajar dan semua error lain fatal; evaluasi lagi bila varian AppError bertambah.
- Backup database lokal dan perlindungan file `pos.db` pada profil Windows perlu masuk prosedur operasional sebelum rilis.
- `pnpm.cmd build` lulus, tetapi Vite memberi warning bahwa `__dirname` pada `vite.config.ts` tidak didukung oleh native config loader yang kelak menjadi default; tinjau saat pembaruan Vite.

## Catatan untuk FASE 4

- Checkout lama FASE 1 mengurangi stok lewat movement `sale`. Stok order sudah berkurang saat item masuk lewat `order_add`; pembayaran order tidak boleh menjalankan checkout lama dengan pengurangan stok kedua.
- Pembayaran harus merujuk order, menyimpan relasi order/transaksi, dan mengisi `orders.closed_at` agar meja bebas. Tentukan apakah `transactions` lama ditambah `order_id` lewat migrasi baru atau dibuat relasi lain; jangan menyamakan transaksi lama yang tidak berasal dari order.
- Order `served` yang belum dibayar tetap menempati meja dan `cancel_order` menolak status served. FASE 4 perlu mekanisme eksplisit untuk tutup/void order served yang tidak dibayar, alasan dan history penutupan, tanpa movement stok baru.
- Cancel setelah served adalah void/refund FASE 4; perlukan audit pembayaran, pembalikan kas, serta aturan stok yang tidak mengembalikan menu yang sudah disajikan secara otomatis.
- Putuskan diskon, pajak, dan service charge serta urutan kalkulasi dan pembulatan dalam integer rupiah sebelum implementasi.
- Rancang struk pelanggan, tiket dapur, cetak ulang, identitas printer/kertas, dan snapshot yang dipakai untuk cetak historis.
- Invoice sequence lama memakai tabel sequence transaksi dan `transaction_sequence_lock`. Tentukan apakah nomor invoice order memakai sequence lama atau sequence baru, lalu pertahankan lock sebagai langkah pertama transaksi tulis.
- Laporan harian harus memakai zona bisnis lokal OS yang sama dengan kode order, sementara timestamp tetap UTC; definisikan batas hari dan perilaku saat zona OS berubah.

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
- 2026-12-22: Langkah 3.6a diterima pengguna. Order served yang belum dibayar tetap memegang meja; cancel dari served ditolak; cancel sebelum served atau checkout FASE 4 melalui `closed_at` melepas meja.
- 2026-12-22: Langkah 3.6b dan penutupan backend FASE 3 siap ditinjau. Tes campuran deterministik menjalankan lima seed × tiga putaran × delapan task × 30 operasi (3.600 operasi), dengan checker invariant setelah setiap putaran; tidak ada error internal/locked. Suite akhir 205/205 lulus tiga kali berturut-turut; daftar 205 tes, `cargo check`, `git diff --check`, dan `pnpm.cmd build` lulus. `cargo clippy` selesai dengan 16 warning dan 0 error; rincian lama/fase 3 dicatat di Catatan Security Audit. Total command handler 37 dan tabel input/validasi didokumentasikan. FASE 3 berstatus SIAP DITINJAU, bukan SELESAI.
- 2026-12-22: Pengguna meninjau hasil penutupan dan menyatakan FASE 3 SELESAI. FASE 4 berstatus BELUM DIMULAI, menunggu keputusan desain.
- 2026-12-22: FASE 4 4.1–4.5b selesai di-commit (`92c9d49`, `c7b782d`, `ec5900c`, `f46c66e`, `023251d`, `0776836`). Suite sampai 4.5b: 242 tes lulus.
- 2026-12-22: FASE 4 langkah 4.6 siap ditinjau: `get_transaction` dan `list_transactions` diperluas untuk membaca transaksi legacy maupun order (filter tanggal lokal dikonversi ke rentang UTC `[awal, akhir)` agar index tetap terpakai, `source`, `payment_method`, pencarian invoice ter-escape, urutan stabil `created_at DESC, id DESC`, `total_count`), dan command `get_order_payment(order_id)` ditambahkan (total 48 command). FASE 4 tetap BELUM SELESAI.
