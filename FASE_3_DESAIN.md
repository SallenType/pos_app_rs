# FASE 3 — Desain Order Management & Kitchen Workflow

**Status:** seluruh cakupan backend FASE 3, termasuk langkah 3.6a dan 3.6b, siap ditinjau. FASE 3 belum dinyatakan selesai; keputusan penutupan akhir ada pada pengguna.

## 1. Batas cakupan dan keputusan yang ditetapkan

- Meja adalah data tetap: label unik tanpa membedakan kapital setelah trim, status aktif/nonaktif; meja dengan order terbuka tidak dapat dinonaktifkan. Pindah/gabung meja ditunda.
- Order: `dine_in` wajib memiliki meja aktif; `takeaway` tanpa meja, nama pemesan opsional.
- Kode `ORD-YYYYMMDD-001`, urut/reset per tanggal bisnis waktu lokal OS. Timestamp database tetap UTC. Zona waktu lokal OS adalah zona bisnis V1.
- Semua menu melacak stok menu/porsi V1.
- Item menyimpan snapshot nama/harga menu, qty 1–999, dan catatan opsional.
- Status order maju `pending → preparing → ready → served`, tanpa mundur; semua perubahan masuk history.
- Status item juga maju satu langkah `pending → preparing → ready → served`, dengan tambahan status terminal `cancelled`. Antrean dapur berbasis item.
- Order terpisah dari Payment, masih bisa ditambah item sebelum checkout. Checkout/transaksi FASE 1 tidak diubah di FASE 3.
- Cancel order hanya dari `pending`, `preparing`, atau `ready`; dari `served` ditolak. Cancel dari `pending` bebas; dari `preparing`/`ready` wajib alasan.
- Item `pending` boleh dibatalkan tanpa alasan dan stok dikembalikan. Item `preparing`/`ready` memerlukan alasan dan stok tidak dikembalikan. Item `served` tidak dapat dibatalkan.
- Produk boleh dinonaktifkan saat dipakai order terbuka; pemulihan stok `order_cancel_restore` tetap berlaku untuk produk nonaktif sesuai migration 0009.
- Tidak ada login/peran di FASE 3.

## 2. Usulan skema SQLite

Semua ID UUID `TEXT`, timestamp ISO 8601 UTC, dan uang/qty `INTEGER`. Contoh batas nilai rupiah mengikuti batas backend saat ini.

### `dining_tables`

| Kolom | Tipe | Constraint / maksud |
|---|---|---|
| `id` | TEXT | Primary key UUID |
| `label` | TEXT | `NOT NULL`, trim tidak kosong, maksimal 80 karakter |
| `is_active` | INTEGER | `NOT NULL DEFAULT 1 CHECK (is_active IN (0,1))` |
| `created_at` | TEXT | `NOT NULL`, default UTC |
| `updated_at` | TEXT | `NOT NULL`, default UTC |

Unique index `label COLLATE NOCASE`; service melakukan trim sebelum insert/update. FK dari order memakai `ON DELETE RESTRICT`; meja tidak dihapus fisik. Meja dengan order terbuka ditolak saat dinonaktifkan.

### `orders`

| Kolom | Tipe | Constraint / maksud |
|---|---|---|
| `id` | TEXT | Primary key UUID |
| `order_code` | TEXT | `NOT NULL UNIQUE`, `ORD-YYYYMMDD-NNN` |
| `order_type` | TEXT | `NOT NULL CHECK (order_type IN ('dine_in','takeaway'))` |
| `dining_table_id` | TEXT | Nullable FK `dining_tables(id) ON DELETE RESTRICT` |
| `customer_name` | TEXT | Nullable, trim dan maksimal 120 karakter |
| `status` | TEXT | `NOT NULL DEFAULT 'pending' CHECK (status IN ('pending','preparing','ready','served','cancelled'))` |
| `subtotal` | INTEGER | `NOT NULL DEFAULT 0`, nonnegatif dan dalam batas; jumlah line total item yang tidak cancelled |
| `closed_at` | TEXT | Nullable; cancel mengisi, checkout FASE 4 mengisi saat pembayaran/penutupan |
| `close_reason` | TEXT | Nullable untuk alasan penutupan administratif FASE 4; bukan kolom Payment |
| `created_at` | TEXT | `NOT NULL`, default UTC |
| `updated_at` | TEXT | `NOT NULL`, default UTC |

CHECK tipe/meja: dine-in wajib memiliki meja; takeaway wajib tanpa meja. Tidak ada kolom payment, paid, atau payment method.

### `order_items`

| Kolom | Tipe | Constraint / maksud |
|---|---|---|
| `id` | TEXT | Primary key UUID |
| `order_id` | TEXT | `NOT NULL` FK `orders(id) ON DELETE RESTRICT` |
| `product_id` | TEXT | `NOT NULL` FK `products(id) ON DELETE RESTRICT`; produk tetap soft delete |
| `product_name` | TEXT | `NOT NULL`, snapshot nama |
| `unit_price` | INTEGER | `NOT NULL CHECK (unit_price BETWEEN 0 AND 9_000_000_000_000_000)`, snapshot harga |
| `qty` | INTEGER | `NOT NULL CHECK (qty BETWEEN 1 AND 999)` |
| `line_total` | INTEGER | `NOT NULL CHECK (line_total = unit_price * qty)` dan batas integer backend |
| `notes` | TEXT | Nullable; trim tidak kosong bila diisi, maksimal 500 karakter |
| `status` | TEXT | `NOT NULL DEFAULT 'pending' CHECK (status IN ('pending','preparing','ready','served','cancelled'))` |
| `created_at` | TEXT | `NOT NULL`, default UTC |

Service menghitung `line_total` dengan `checked_mul` sebelum insert; CHECK DB menjadi penjaga kedua. Index `(order_id, created_at, id)` untuk item dan `(order_id, status)` untuk antrean item dapur. Histori status item ada di tabel berikut.

### `order_status_history`

Kolom: `id TEXT PRIMARY KEY`, `order_id TEXT NOT NULL REFERENCES orders(id) ON DELETE RESTRICT`, `from_status TEXT NULL`, `to_status TEXT NOT NULL`, `reason TEXT NULL`, `changed_at TEXT NOT NULL` default UTC. `to_status` dibatasi enum order. Baris awal adalah `NULL → pending`. Cancel dari selain pending mewajibkan alasan 1–200 karakter. Index `(order_id, changed_at, id)`. Order update dan history insert satu transaksi; history dilindungi trigger dari update/delete langsung.

### `order_item_status_history`

Kolom: `id TEXT PRIMARY KEY`, `order_item_id TEXT NOT NULL REFERENCES order_items(id) ON DELETE RESTRICT`, `from_status TEXT NULL`, `to_status TEXT NOT NULL`, `reason TEXT NULL`, `changed_at TEXT NOT NULL` default UTC. Status dibatasi enum item. Insert item mencatat `NULL → pending`; cancel dari pending tidak perlu alasan, preparing/ready wajib alasan. Index `(order_item_id, changed_at, id)`. History tidak diubah/dihapus langsung.

### `order_sequences`

| Kolom | Tipe | Constraint / maksud |
|---|---|---|
| `business_date` | TEXT | Primary key, `YYYYMMDD` waktu bisnis lokal |
| `last_number` | INTEGER | `NOT NULL CHECK (last_number > 0)` |

Format nomor minimum tiga digit, terus bertambah di atas 999. Alokasi dalam transaksi menggunakan `transaction_sequence_lock` dan `INSERT ... ON CONFLICT DO UPDATE ... RETURNING last_number`; `orders.order_code UNIQUE` menjadi penjaga akhir.

## 3. Tanggal bisnis dan kode order

Kode order memakai tanggal kalender lokal mesin aplikasi, sedangkan timestamp `created_at` tetap UTC. Implementasi SQLite yang disarankan: `SELECT strftime('%Y%m%d','now','localtime')` ketika order dibuat. Ini tidak memerlukan crate timezone baru dan memakai zona waktu OS.

Zona waktu OS adalah zona bisnis V1. Tanggal bisnis diperoleh lewat SQLite `date('now','localtime')` atau `strftime('%Y%m%d','now','localtime')`; timestamp yang disimpan tetap UTC. Supaya tes tidak bergantung jam nyata, pisahkan perolehan tanggal dari alokasi sequence. Jalur publik membaca tanggal lokal di dalam transaksi, sedangkan helper internal menerima `business_date` eksplisit. Tes SQLite memasukkan tanggal tetap, misalnya `20261231`, dan memeriksa sequence berlanjut di hari sama serta mulai dari 1 di hari berikutnya.

## 4. State machine, cascade, dan stok

### Transisi order

| Dari | Ke | Validasi dan efek |
|---|---|---|
| Belum ada | `pending` | Buat order; catat history awal |
| `pending` | `preparing` | Valid; item `pending` maju ke `preparing` |
| `preparing` | `ready` | Valid; item `preparing` maju ke `ready` |
| `ready` | `served` | Valid hanya jika tidak ada item aktif berstatus `pending` atau `preparing`; item `ready` maju ke `served` |
| `pending` | `cancelled` | Valid tanpa alasan; semua item belum cancelled menjadi cancelled, stok hanya dipulihkan untuk item yang belum pernah dibatalkan |
| `preparing` / `ready` | `cancelled` | Valid dengan alasan; pending item dipulihkan, preparing/ready tidak dipulihkan; item aktif menjadi cancelled |
| `served` | `cancelled` | Ditolak |
| Status apa pun | mundur, lompat, atau transisi dari cancelled | Ditolak |

Cascade order hanya mengubah item yang statusnya **tepat satu langkah di belakang status tujuan**. Contoh: saat order `preparing → ready`, item preparing menjadi ready; item pending tetap pending. Item cancelled tidak ikut cascade. Setiap perubahan order/item menulis history pada transaksi yang sama.

### Transisi item dan interaksi dengan order

- Item hanya maju satu langkah `pending → preparing → ready → served`, atau menuju `cancelled` sesuai aturan pembatalan; tidak ada mundur/lompatan.
- `transition_order_item_status` mengizinkan item maju satu langkah secara independen setelah order meninggalkan `pending`. Order `pending` menolak transisi item dengan pesan “Pesanan belum diproses”. Status order tidak berubah otomatis.
- Order `→ served` ditolak selama ada item aktif pending/preparing; cascade melayani item ready. Ini mencegah order dinyatakan selesai ketika masih ada item yang belum siap.
- Item tambahan pada order yang sudah berjalan selalu mulai `pending`. Item terlihat di antrean dapur meskipun status header order sudah lebih maju dan dapat maju sendiri sampai `served`. Header order tidak pernah mundur.
- Item served tidak dapat dibatalkan. Cancel order served ditolak.

### Pembatalan, subtotal, dan stok

- Tambah item hanya pada order yang `closed_at IS NULL` dan tidak cancelled. Produk menu harus aktif dan stok cukup. Harga/nama diambil dari DB.
- Semua menu, dine-in maupun takeaway, memakai stok.
- Tambah item: hitung `unit_price.checked_mul(qty)`, insert item, update subtotal, dan tulis `order_add` (delta negatif) dalam satu transaksi.
- Invarian subtotal untuk order yang belum cancelled: `orders.subtotal = COALESCE(SUM(order_items.line_total) untuk item dengan status <> 'cancelled', 0)`. Cancel item menghitung ulang subtotal dalam transaksi yang sama. Saat order dibatalkan, subtotal dibekukan pada nilai saat pembatalan dan tidak diubah menjadi nol; `line_total` item tetap tersimpan. Invarian penjumlahan tidak berlaku untuk order cancelled.
- Cancel item pending: ubah status ke cancelled, kurangi subtotal, dan pulihkan qty melalui `order_cancel_restore`.
- Cancel item preparing/ready: alasan wajib, status menjadi cancelled, subtotal berkurang, stok tidak dipulihkan. Cancel item berstatus `served` ditolak.
- Cancel order pending: pulihkan hanya item yang belum berstatus cancelled, lalu tandai item-item itu cancelled. Subtotal dibekukan pada nilai saat pembatalan. Movement restore untuk item cancelled yang sebelumnya sudah dipulihkan tidak boleh dibuat lagi.
- Cancel order preparing/ready: alasan wajib; pulihkan hanya item yang masih pending dan belum cancelled. Item preparing/ready sudah dianggap diproses dan stok tidak dipulihkan.
- Semua baris order/item dipertahankan untuk audit. Checkout FASE 4 tidak boleh mengurangi stok lagi karena stok sudah berkurang saat item masuk.

## 5. Satu meja satu order terbuka

Order terbuka berarti `status <> 'cancelled' AND closed_at IS NULL`; jadi pending, preparing, ready, dan served tetap menempati meja sampai cancel atau checkout FASE 4. Takeaway tidak terikat meja.

```sql
CREATE UNIQUE INDEX idx_orders_one_open_per_table
    ON orders(dining_table_id)
    WHERE order_type = 'dine_in'
      AND dining_table_id IS NOT NULL
      AND status <> 'cancelled'
      AND closed_at IS NULL;
```

Service mengambil lock dan memvalidasi meja aktif. Partial unique index menjadi penjaga akhir untuk dua request bersamaan. Meja nonaktif tidak menerima order baru dan tidak dapat dinonaktifkan selama memiliki order terbuka.

## 6. Dampak inventory ledger

Movement baru: `order_add` (delta negatif) dan `order_cancel_restore` (delta positif). Tambahkan nullable `order_id` dan `order_item_id` FK ke orders/items, `ON DELETE RESTRICT`; movement order wajib mengisi keduanya, movement lama tetap NULL. Tambahkan unique partial index pada `order_item_id` untuk `order_cancel_restore` agar pemulihan item tidak bisa dicatat ganda.

CHECK `movement_type` di ledger saat ini tidak dapat diperluas dengan `ALTER COLUMN`. SQLite perlu rebuild seperti pola migration 0006: buat tabel baru dengan dua tipe movement dan kolom FK, salin seluruh baris termasuk physical stock, lalu pulihkan index, FK, dan trigger apply/validate/immutable. Tabel order/item dibuat lebih dahulu agar referensi tersedia. Usulan urutan: migration 3.1a membuat tabel order tanpa menyentuh ledger; 3.1b rebuild ledger. Tes upgrade harus memulai dengan ledger lama berisi data dan membuktikan data/trigger tetap utuh.

Risiko rebuild adalah hilangnya baris lama, FK, opname, atau trigger integritas. Alternatif tanpa rebuild: gunakan `stock_out`/`stock_in` dengan order code pada reason; tidak perlu memperluas CHECK tetapi audit dan FK order/item kurang kuat. **Rekomendasi:** movement type khusus dan rebuild migration baru yang diuji upgrade.

## 7. Command/service dan urutan langkah

Semua command DB `async AppResult<T>`; alur `commands → services → repositories`. Setiap langkah memiliki tes SQLite terisolasi, satu fungsi tes per skenario.

| Langkah | Cakupan, command utama, dan tes wajib |
|---|---|
| **3.1a** | Buat `dining_tables`, `orders`, `order_items`, `order_status_history`, `order_item_status_history`, dan `order_sequences`; model saja. **Tidak menyentuh `inventory_movements`.** Tes fresh/upgrade tabel, constraint, FK, index, history immutable, dan alokasi date yang diinjeksi. |
| **3.1b** | Rebuild `inventory_movements`: tambah `order_add`, `order_cancel_restore`, `order_id`, `order_item_id`; pulihkan trigger/index/FK. Tes upgrade dengan ledger berisi data lama, trigger, FK, dan penolakan restore ganda. |
| **3.2** | Meja: `create_dining_table`, `list_dining_tables`, `update_dining_table`, `set_dining_table_active`. Service/repository label trim/unik, aktif, dan larangan menonaktifkan meja terbuka. Tes per skenario termasuk race index jika relevan. |
| **3.3** | Order dasar: `create_order`, `get_order`, `list_orders`, `list_open_orders`. Validasi dine-in/takeaway, meja aktif, kode harian, order pending dan history awal. Tes kode reset/increment dengan business date diinjeksi, FK/tabel, dan satu meja satu order. |
| **3.4** | Item: `add_order_item`, `cancel_order_item`, `get_order_item_status_history`. Snapshot, qty 1–999, `checked_mul`, ledger, pemulihan sekali, pembatalan berdasarkan status, subtotal excludes cancelled. Tes rollback stok+item+subtotal+ledger dan invariant subtotal. |
| **3.5** | Workflow: `transition_order_status`, `transition_order_item_status`, `cancel_order`, `get_order_status_history`. Cascade satu langkah di belakang, guard order served, alasan cancel, no-backward, item cancellation, dan restore selektif. Tes setiap transisi valid/tidak valid serta history atomik. |
| **3.6a** | Antrean dapur baca-saja berisi item aktif dari order yang sudah meninggalkan pending; default status pending/preparing/ready, served jika diminta; filter tipe/meja, pagination, sorting allowlist, FIFO, dan hitungan status sebelum pagination. Pemeriksa `assert_all_invariants` mengaudit ledger/stok, subtotal, restore, meja, history, closure, dan sequence. Tes siklus hidup lintas dine-in/takeaway, stok, snapshot, dan query. Tujuh tes untuk antrean, tujuh untuk checker, tujuh untuk siklus hidup. |
| **3.6b** | Stress test campuran deterministik memakai lima seed, tiga putaran per seed, delapan task paralel, dan 30 operasi per task per putaran, meliputi order, item, checkout lama, inventory, meja, dan status produk. Error validasi/NotFound diizinkan; error internal gagal. Pemeriksa seluruh invarian berjalan setelah setiap putaran. |

Susunan file: `models/dining_table.rs`, `models/order.rs`, repository/service/command `dining_table` dan `order`, migration berurutan, serta tes terisolasi. Wrapper frontend menunggu fase frontend yang disetujui.

## 8. Serialisasi dan konkurensi

- **Sequence kode:** ambil `transaction_sequence_lock` sebelum membaca tanggal bisnis/alokasi `order_sequences` dan insert order.
- **Tambah/cancel item dan cancel order:** ambil lock yang sama sebelum membaca status/stok, ubah order/item/subtotal, dan insert ledger. Unique restore index mencegah pemulihan ganda.
- **Dua order satu meja:** lock sebelum check/insert; unique partial index sebagai penjaga database. Konflik menghasilkan error meja sudah dipakai.
- **Transisi order dan item bersamaan:** kedua command mengambil lock sebelum baca status; yang kedua membaca state terbaru, memvalidasi target terhadap status order/item baru, lalu sukses atau mendapat error validasi yang dapat diprediksi. History dan perubahan data satu transaksi.
- Semua alur mengambil lock pertama dengan urutan sama, baru order → item → product/ledger/sequence. Dengan SQLite single writer, global lock memang kasar namun konsisten dengan invoice dan inventory saat ini.

## 9. Pertanyaan terbuka / asumsi

1. **Zona waktu bisnis:** disetujui memakai zona waktu OS sebagai zona bisnis V1; tanggal kode order dihitung dari waktu lokal OS, sedangkan timestamp tetap UTC.
2. **Item served dibatalkan:** ditolak; item served tidak dapat dibatalkan.
3. **Penutupan order tidak dibayar:** ditangani di FASE 4. Order served yang belum dibayar tetap menempati meja; cancel dari served ditolak. Checkout FASE 4 mengisi `orders.closed_at` untuk melepas meja. FASE 4 juga perlu mekanisme eksplisit menutup order served yang tidak dibayar, mencatat alasan/closure history, dan tidak membuat movement stok baru.
4. **Subtotal setelah order cancel:** disetujui tetap beku pada nilai saat pembatalan. `line_total` item tetap tersimpan; invarian subtotal terhadap item non-cancelled hanya berlaku untuk order yang belum cancelled.

## Batas langkah ini

Desain FASE 3 telah disetujui dan backend siap ditinjau. Langkah penutupan ini tidak menandai FASE 3 SELESAI; pengguna yang menyatakan penutupan fase.
