# FASE 4 — Desain Payment, Transaction & Receipt

**Status:** SEDANG DIDESAIN. Keputusan pengguna untuk desain 4.0 sudah dimasukkan; implementasi FASE 4 belum dimulai dan tetap menunggu persetujuan desain final.

## 1. Tujuan, batas, dan keputusan awal

FASE 4 menghubungkan pembayaran penuh ke order restoran yang sudah ada, mencatat transaksi dan snapshot harga, menyusun struk serta tiket dapur di backend, dan mencatat permintaan cetak ulang. Pembayaran tunai, QRIS, transfer, dan kartu dicatat tanpa integrasi gateway. Split bill dan pembayaran sebagian berada di luar V1. Pembayaran hanya untuk order `served` dengan semua item aktif berstatus `served`; bayar di depan memerlukan `paid_at` terpisah dari `closed_at` dan menjadi fitur lanjutan di luar V1.

Rancangan mengikuti keputusan FASE 3: stok menu sudah berkurang melalui `order_add` ketika item ditambahkan. Pembayaran order **tidak menulis movement stok**. Order `served` yang belum dibayar tetap menempati meja; pembayaran atau aksi tutup tanpa bayar mengisi `orders.closed_at`. Pembatalan order dari `served` tetap ditolak.

Harga menu V1 belum termasuk pajak; pajak ditambahkan terpisah. Tarif PPN default 0%. Harga termasuk pajak tidak didukung di V1. Diskon V1 hanya dipilih kasir dari satu diskon master aktif; tidak ada input nominal/persen bebas saat checkout, diskon per item, atau aturan otomatis. Diskon master tidak dihapus fisik, hanya dinonaktifkan. Snapshot nama, jenis, nilai, dan nilai rupiah diskon disimpan pada transaksi agar penonaktifan/perubahan master tidak mengubah histori.

## 2. Nasib transaksi FASE 1

### Rekomendasi: gunakan `transactions` dan `transaction_items` yang sama secara backward-compatible

Tambahkan `source` (`standalone` atau `order`), relasi order nullable, dan kolom komponen pembayaran/snapshot ke `transactions`; tambahkan relasi nullable ke `order_items` pada `transaction_items`. Baris lama tetap utuh dan memperoleh `source = 'standalone'` dari default konstan serta `order_id IS NULL`; pembayaran baru memiliki `source = 'order'` dan `order_id` unik. Trigger konsistensi menegakkan standalone ⇔ order_id NULL dan order ⇔ order_id non-NULL. `transaction_items` tetap menjadi snapshot item yang ditagih. Untuk pembayaran order, salin hanya item aktif saat transaksi dibentuk dan kaitkan masing-masing dengan `order_item_id`.

Ini menghindari dua sumber daftar transaksi/invoice dan mempertahankan data transaksi lama, invoice, serta bentuk historis yang dibaca `get_transaction`/`list_transactions`. FASE 1 membuat transaksi standalone dari keranjang produk dan mencatat movement `sale`; pembayaran order hanya membuat transaksi dari order dan **tidak** memanggil jalur penjualan inventory tersebut.

Migrasi baru tidak mengubah 0001–0009. Gunakan `ALTER TABLE ... ADD COLUMN` hanya untuk kolom yang dapat ditambah aman dengan default konstan (mis. `source DEFAULT 'standalone'`, tarif/nominal DEFAULT 0, relasi nullable). Jalankan `DROP TRIGGER IF EXISTS` lalu `CREATE TRIGGER` untuk validasi insert/update yang baru; jangan rebuild tabel transaksi bila tidak diperlukan. Trigger menegakkan source/order_id, batas komponen, kembalian, serta `total = subtotal - discount + service_charge + tax`. Default konstan mempertahankan semua baris lama sebagai standalone dengan total lama yang tetap sah (komponen baru nol). Migrasi juga menambah trigger/index relasi ledger yang dijelaskan di bawah. Tidak ada baris transaksi lama yang dihapus atau ditulis ulang.

Jalur lama `services::transaction::create` dan command `create_transaction` ditandai deprecated. Tes karakterisasi FASE 1 tetap dipertahankan. Command itu tidak dipakai oleh alur order baru; pembayaran order hanya memakai `pay_order`. Pilihan apakah command deprecated dilepas dari `generate_handler!` atau tetap tersedia untuk transaksi standalone legacy ditentukan di 4.1, dengan rekomendasi melepasnya dari UI/handler runtime agar tidak mungkin memangkas stok order lewat `sale` kedua. `get_transaction` dan `list_transactions` tetap membaca histori lama dan baru.

| Opsi | Kelebihan | Risiko dan dampak data/tes |
|---|---|---|
| Pakai ulang `transactions`/`transaction_items` (direkomendasikan) | Satu daftar transaksi dan satu tabel invoice; histori FASE 1 tetap terbaca; satu unique invoice dan satu sequence. | Perlu migrasi additive serta penggantian trigger total. Tes lama checkout tetap menguji standalone `sale`; tes payment baru membuktikan no-sale. Query detail/list harus menangani nullable `order_id`/`order_item_id`. |
| Tabel baru `payments`/`payment_items`, tabel lama berdampingan | Tidak mengubah trigger transaksi lama; aturan order-payment terisolasi. | Dua daftar/nomor transaksi, duplikasi query laporan/detail, risiko invoice bentrok lintas tabel karena `UNIQUE` tidak lintas tabel, serta migrasi/rekonsiliasi data lebih rumit. Tes lama tetap hidup, tetapi perlu tes agregasi dua tabel. |
| Mengganti atau menghapus tabel lama | Model terlihat bersih bila hanya melihat order baru. | Risiko tertinggi: merusak histori produksi dan tes checkout, memerlukan konversi data yang tidak punya order. Tidak direkomendasikan. |

### Jaminan tidak ada pengurangan stok dua kali

Pembayaran baru berjalan dari `order_id`, membaca `orders` dan `order_items` aktif, menyimpan header/item transaksi serta menutup order dalam satu transaksi SQL. Jalur ini tidak memanggil `inventory::record_as(..., "sale")`, tidak mengubah stok produk, dan tidak mengubah ledger. Selain larangan di service, usulan migrasi menambah `inventory_movements.transaction_id` nullable FK ke `transactions`. Untuk movement `sale` baru, trigger mewajibkan `transaction_id` menunjuk transaksi `source='standalone'`; jalur legacy mengikat sale ke transaksi standalone yang membuatnya. Sale tanpa referensi transaction ditolak setelah migrasi, sementara movement sale historis tetap null dan tidak diubah. Maka transaksi `source='order'` tidak dapat menjadi sumber sale yang terikat. Tes memeriksa trigger, stok/movement sebelum-sesudah payment, dan rantai ledger.

## 3. Skema usulan

Semua ID tetap UUID `TEXT`, waktu tersimpan ISO 8601 UTC, uang rupiah INTEGER, aritmetika Rust memakai checked arithmetic. Batas nilai uang mengikuti batas backend saat ini (`9_000_000_000_000_000`). Rancangan ini adalah usulan; nama/constraint final ditentukan setelah persetujuan.

### `store_settings` — satu baris `id = 1`

| Kolom | Tipe dan aturan |
|---|---|
| `id` | INTEGER PRIMARY KEY CHECK (`id = 1`) |
| `store_name` | TEXT NOT NULL DEFAULT ''; service mewajibkan tidak kosong ketika konfigurasi disimpan |
| `address`, `phone` | TEXT NULL; phone untuk header bila tersedia |
| `tax_rate_bps` | INTEGER NOT NULL DEFAULT 0, CHECK 0..10000 |
| `service_rate_bps` | INTEGER NOT NULL DEFAULT 0, CHECK 0..10000 |
| `paper_width_mm` | INTEGER NULL sampai dipilih; jika terisi CHECK 58 atau 80 |
| `characters_per_line` | INTEGER NULL sampai dipilih; jika terisi CHECK 16..80 |
| `receipt_footer` | TEXT NULL, panjang dibatasi aplikasi |
| `is_configured` | INTEGER NOT NULL DEFAULT 0 CHECK 0/1; update settings mengubah menjadi 1 setelah nama toko valid |
| `updated_at` | TEXT NOT NULL UTC |

Tarif disimpan sebagai basis points (1 bp = 0,01%; 10000 bp = 100%). Pembayaran menyalin tarif dan nominal hasil kalkulasi; perubahan pengaturan hanya berlaku bagi pembayaran baru.
Migrasi membuat singleton row awal `id=1`, nama kosong, tarif pajak/service 0, width/characters NULL, dan `is_configured=0`; payment ditolak sampai nama toko diisi. Width/characters dapat diatur kemudian dan hanya mengatur formatter backend, belum memilih transport, driver, atau printer fisik.

### `discounts` — diskon master

| Kolom | Tipe dan aturan |
|---|---|
| `id` | TEXT PRIMARY KEY |
| `name` | TEXT NOT NULL, trim, panjang terbatas, tidak kosong |
| `discount_type` | TEXT NOT NULL CHECK `fixed` atau `percent` |
| `value` | INTEGER NOT NULL; nominal rupiah untuk fixed atau basis points untuk percent |
| `is_active` | INTEGER NOT NULL CHECK 0/1; gunakan nonaktifkan, bukan hapus histori |
| `valid_from`, `valid_until` | TEXT NULL, tanggal bisnis lokal `YYYY-MM-DD`; batas inklusif |
| `created_at`, `updated_at` | TEXT NOT NULL UTC |

Persentase dibatasi 0..10000 bp. Nilai nominal nonnegatif; saat dipilih, nilai tidak boleh melampaui subtotal aktif order. Cek aktif/periode dan snapshot dilakukan di dalam transaksi payment setelah lock. Tidak ada command DELETE dan trigger database menolak penghapusan fisik; pemilik hanya mengubah `is_active`. Index yang disarankan: `(is_active, valid_from, valid_until, name)`.

### `transactions` dan `transaction_items` — pembayaran/order dan histori lama

Kolom `transactions` lengkap: `id TEXT PRIMARY KEY`; `invoice_no TEXT NOT NULL UNIQUE`; `subtotal INTEGER NOT NULL`; `discount INTEGER NOT NULL DEFAULT 0`; `total INTEGER NOT NULL`; `paid INTEGER NOT NULL`; `change_amount INTEGER NOT NULL DEFAULT 0`; `payment_method TEXT NOT NULL DEFAULT 'cash'`; `created_at TEXT NOT NULL UTC`; dan kolom baru di bawah. Semua uang/komponen nonnegatif dan paling banyak 9e15. Trigger memvalidasi relasi source, metode, aritmetika total, dan bahwa tunai `paid >= total` sedangkan non-tunai `paid = total`/change nol.

| Kolom `transactions` baru | Tipe dan aturan |
|---|---|
| `source` | TEXT NOT NULL DEFAULT `'standalone'` CHECK `standalone`/`order`; default konstan untuk upgrade data lama |
| `order_id` | TEXT NULL FK `orders(id)` ON DELETE RESTRICT; unique partial index saat non-NULL, memastikan satu pembayaran/order |
| `discount_id` | TEXT NULL FK `discounts(id)` ON DELETE SET NULL; hanya relasi, bukan sumber histori |
| `discount_name_snapshot` | TEXT NULL; nama diskon saat dibayar |
| `discount_type_snapshot` | TEXT NULL CHECK `fixed`/`percent` saat diskon dipakai |
| `discount_value_snapshot` | INTEGER NULL; rupiah atau basis points sebagaimana tipe snapshot |
| `discount` | Kolom lama tetap nominal rupiah hasil diskon, default 0 |
| `actor_label` | TEXT NULL; label opsional yang dikirim operator, bukan identitas terverifikasi/autentikasi |
| `service_rate_bps`, `service_charge` | INTEGER NOT NULL DEFAULT 0, nonnegatif dan dalam batas |
| `tax_rate_bps`, `tax_amount` | INTEGER NOT NULL DEFAULT 0, nonnegatif dan dalam batas |
| `receipt_snapshot_json`, `receipt_text` | TEXT NULL untuk baris legacy; `receipt_snapshot_json` wajib diisi saat `pay_order` (4.4), sementara `receipt_text` dibiarkan NULL pada 4.4 dan diisi oleh renderer teks pada 4.7a agar struk lama dapat dirender ulang identik |

Untuk `transaction_items`, tambah `order_item_id TEXT NULL REFERENCES order_items(id) ON DELETE RESTRICT` dan unique partial index pada nilai non-NULL. Baris FASE 1 tetap NULL. Item order baru menyimpan snapshot nama/harga/qty/line_total; `product_id` tetap menunjuk produk sesuai skema lama. Index tambahan: `transactions(order_id)` (unique partial sudah mencakup) dan `transaction_items(order_item_id)`.

Trigger insert/update memastikan `(source = 'standalone' AND order_id IS NULL)` atau `(source = 'order' AND order_id IS NOT NULL)`. `payment_method` menerima `cash`, `qris`, `transfer`, `card` lewat validasi Rust dan CHECK di database. `invoice_no` tetap unik di tabel bersama. Satu transaksi merepresentasikan satu pembayaran lunas. Index: unique partial `transactions(order_id) WHERE order_id IS NOT NULL`, `transactions(created_at, invoice_no)`, serta unique invoice lama.

Kolom `transaction_items` lengkap: `id TEXT PRIMARY KEY`, `transaction_id TEXT NOT NULL FK transactions(id) ON DELETE CASCADE`, `product_id TEXT NOT NULL FK products(id)`, `product_name TEXT NOT NULL`, `price INTEGER NOT NULL`, `qty INTEGER NOT NULL CHECK qty > 0`, `line_total INTEGER NOT NULL CHECK line_total = price * qty`; tambah `order_item_id TEXT NULL FK order_items(id) ON DELETE RESTRICT`. Legacy item mempertahankan `order_item_id IS NULL`. Index tetap `transaction_id` dan `product_id`, ditambah unique partial `order_item_id` non-NULL.

`inventory_movements` tidak direbuild: tambah `transaction_id TEXT NULL REFERENCES transactions(id) ON DELETE RESTRICT` (NULL default konstan, historis tidak berubah). Tambah index `transaction_id`. Trigger insert menolak `sale` baru tanpa transaction id atau yang transaction-nya `source != 'standalone'`; update movement tetap dilarang. Repository legacy mengikat movement sale ke header standalone terkait. Order payment tidak menulis movement sama sekali. Karena trigger terhubung ke sumber transaksi, database juga menolak sale yang secara eksplisit ditautkan ke pembayaran order.

### `order_closure_history` — tutup tanpa bayar

| Kolom | Tipe dan aturan |
|---|---|
| `id` | TEXT PRIMARY KEY |
| `order_id` | TEXT NOT NULL FK `orders(id)` ON DELETE RESTRICT; unique agar satu kali tutup |
| `closure_type` | TEXT NOT NULL CHECK `unpaid_void` |
| `reason` | TEXT NOT NULL, trim nonkosong, maks 200 karakter |
| `actor_label` | TEXT NULL; label opsional, bukan identitas terverifikasi/autentikasi |
| `closed_at` | TEXT NOT NULL UTC |

Index `(order_id, closed_at)`; tabel append-only dengan trigger immutability seperti history FASE 3. Operasi juga mengisi `orders.closed_at` dan `orders.close_reason` dalam transaksi yang sama. Tidak ada transaksi/payment palsu untuk void tanpa bayar.

### Snapshot receipt, batch tiket, dan log cetak

| Tabel | Kolom penting dan batasan |
|---|---|
| `kitchen_ticket_batches` | `id` PK; `order_id` FK RESTRICT; `batch_no` INTEGER; `payload_json`, `ticket_text`, `created_at`; UNIQUE (`order_id`, `batch_no`). |
| `kitchen_ticket_batch_items` | `batch_id` FK RESTRICT; `order_item_id` FK RESTRICT; `item_kind TEXT NOT NULL CHECK ('add'/'cancel')`; snapshot `product_name`, `qty`, `notes`; UNIQUE (`order_item_id`, `item_kind`) agar satu item boleh punya satu add dan satu cancel correction. Index `batch_id`. |
| `document_print_logs` | `id TEXT PK`; `document_type TEXT CHECK receipt/kitchen_ticket`; `document_id TEXT NOT NULL`; `is_reprint INTEGER CHECK 0/1` yang dihitung backend berdasarkan ada/tidaknya log sebelumnya untuk pasangan type/id; `requested_at TEXT UTC`; `reason TEXT NULL`; `output_text`/hash opsional. Index (`document_type`, `document_id`, `requested_at`). Repository memvalidasi target dengan jenis dokumen karena pasangan polymorphic tidak memakai satu FK langsung. |

Struk awal memakai snapshot di transaksi dan satu log pertama; backend menentukan `is_reprint = 0` karena belum ada log untuk pasangan `(receipt, transaction_id)`. Setiap permintaan berikutnya menghasilkan `is_reprint = 1`. Tiket memakai pasangan `(kitchen_ticket, batch_id)` yang sama. Setiap batch menyimpan item kind add/cancel dan teks snapshot; cetak ulang merujuk batch lama tanpa memasukkan item baru. Sampai printer dipilih, log berarti **permintaan/generasi dokumen**, bukan bukti kertas benar-benar keluar; kelak tambahkan status hasil printer (`queued`, `success`, `failed`) bila pencetakan fisik tersedia.

## 4. Rumus total, pembulatan, dan pembayaran

Semua perhitungan dilakukan pada bilangan bulat. Tarif persentase disimpan sebagai basis points. Pembulatan setiap komponen dilakukan terpisah dengan **round half up** ke rupiah terdekat:

`round_half_up(base × rate_bps / 10000) = floor((base × rate_bps + 5000) / 10000)`

Implementasi memakai integer checked di tipe yang cukup lebar (mis. `i128`), bukan float; setiap hasil dikonversi dan dibatasi ke rentang uang database. Half-up untuk nominal diskon adalah kebijakan yang sengaja menguntungkan pelanggan: pecahan setengah rupiah diskon dibulatkan naik, sehingga rupiah tagihan berkurang.

1. `subtotal = Σ line_total` item aktif pada order; item cancelled diabaikan. Harga menu belum termasuk pajak.
2. Diskon pilihan: fixed = nilai rupiah master; percent = pembulatan half-up dari `subtotal × discount_bps / 10000`. Tidak memilih diskon berarti nominal 0. Diskon nominal/persen tidak boleh membuat subtotal setelah diskon negatif.
3. `discounted_subtotal = subtotal - discount_amount`.
4. `service_charge = round_half_up(discounted_subtotal × service_rate_bps / 10000)`.
5. Basis pajak yang diputuskan: `tax_base = discounted_subtotal + service_charge`; service charge ikut dikenai pajak. `tax = round_half_up(tax_base × tax_rate_bps / 10000)`.
6. `total = discounted_subtotal + service_charge + tax`, dengan checked add.

Contoh berikut memakai angka rupiah, semua komponen dibulatkan sendiri-sendiri dengan half-up:

| # | Subtotal | Diskon | Service | Basis pajak dan pajak | Total |
|---|---:|---:|---:|---:|---:|
| 1. Tanpa diskon, pajak, dan service | 10.000 | 0 | 0% = 0 | 0% × 10.000 = 0 | **10.000** |
| 2. Tanpa diskon/pajak, service saja | 10.000 | 0 | 5% × 10.000 = 500 | 0% × 10.500 = 0 | **10.500** |
| 3. Tanpa diskon/service, pajak saja | 10.000 | 0 | 0 | 11% × 10.000 = 1.100 | **11.100** |
| 4. Diskon nominal, tanpa biaya lain | 10.000 | 1.000 | 0 | 0% × 9.000 = 0 | **9.000** |
| 5. Diskon persen + service + pajak | 10.001 | 2,5% = 250,025 → **250**; sisa 9.751 | 5% × 9.751 = 487,55 → **488** | Basis 10.239; 11% = 1.126,29 → **1.126** | **11.365** |
| 6. Setengah rupiah pada diskon | 1 | 50% × 1 = 0,50 → **1** | 0 | 0 | **0** |
| 7. Setengah rupiah pada pajak | 1 | 0 | 0 | Basis 1; 50% × 1 = 0,50 → **1** | **2** |

Kasus 5 menunjukkan service charge ikut menjadi basis pajak. Tarif default store settings adalah 0%, sehingga sebelum pemilik mengatur tarif, tak ada pajak atau service yang ditambahkan.

Total Rp0 diperbolehkan, misalnya karena diskon master penuh; pembayaran tunai Rp0 sah. Tunai: `paid >= 0` dan `paid >= total`, `change_amount = paid - total`. QRIS/transfer/kartu: `paid == total`, kembalian 0; gateway/reference tidak menjadi bagian V1. Nilai tender tunai dan metode disimpan persis di transaksi.

## 5. Aturan state dan meja

Keputusan: order hanya dapat dibayar bila header order berstatus `served`, belum cancelled, `closed_at IS NULL`, dan **setiap item aktif berstatus `served`**. Harus ada minimal satu item aktif. Jika masih ada item pending/preparing/ready, payment ditolak dengan pesan validasi Bahasa Indonesia yang menyebut item belum selesai disajikan. Order cancelled/closed ditolak. `UNIQUE(order_id)` dan lock mencegah pembayaran ganda. Bayar di depan memerlukan `paid_at` yang terpisah dari `closed_at`; fitur ini di luar V1.

Pembayaran, transaksi/item snapshot, snapshot struk, dan pengisian `orders.closed_at` commit atomik. Status order tetap `served`; tidak ada status `paid` baru di order V1. Meja dianggap bebas karena query FASE 3 mendefinisikan order terbuka dengan `closed_at IS NULL`.

Tutup tanpa bayar hanya untuk order `served`, belum closed, belum punya payment, dan dengan alasan trim nonkosong maks 200 karakter. Jika terdapat item aktif, seluruh item aktif wajib berstatus `served`; bila masih ada item aktif `pending`/`preparing`/`ready`, aksi ditolak dengan pesan Bahasa Indonesia yang menyarankan membatalkan item tersebut terlebih dahulu. Order yang seluruh itemnya sudah dibatalkan (tidak ada item aktif) tetap boleh ditutup tanpa bayar karena tidak ada yang ditagih. Aksi menyimpan `order_closure_history`, `close_reason`, dan `closed_at` dalam satu transaksi; stok tidak dipulihkan. Order tetap berstatus `served` untuk menjelaskan alur dapur, tetapi bukan lagi order terbuka.

Refund/void sesudah payment bukan `cancel_order` dan bukan fitur ini: diperlukan kebijakan kas, audit pembalikan, status payment/refund, nomor dokumen, dan perlakuan menu yang sudah disajikan. Disarankan ditunda ke subfase terpisah; sampai itu ada, transaksi payment bersifat final dan tidak dapat dihapus/diubah lewat API biasa.

## 6. Ledger dan stok

- Saat add item: FASE 3 sudah mencatat `order_add` dan mengurangi stok.
- Saat bayar order: **tidak ada movement**, tidak ada pemeriksaan stok ulang, dan tidak bergantung pada produk masih aktif. Order menyimpan snapshot nama/harga, produk boleh dinonaktifkan setelah item masuk.
- Saat tutup tanpa bayar order served: **tidak ada restore**. Item sudah disajikan/dikonsumsi dan movement sebelumnya tetap benar. Memulihkan stok otomatis akan membuat stok fisik salah.
- Pembatalan sebelum served tetap memakai aturan FASE 3 (`order_cancel_restore` hanya untuk item pending); aturan itu bukan bagian dari pembayaran.

## 7. Struk, tiket dapur, cetak, dan nomor

### Struk pelanggan

Backend membentuk struktur serializable dan teks monospace dari snapshot transaksi, bukan membaca nama/harga produk terkini. Payload memuat nama/alamat/telepon toko, kode order, nomor invoice, waktu bisnis dan timestamp, tipe/meja atau nama pemesan, setiap item (nama, catatan, qty, harga, line total), subtotal, nama/jenis/nilai diskon, service charge, pajak, total, metode, tender, kembalian, dan footer. Snapshot toko/tarif harus diambil dalam transaksi pembayaran agar perubahan settings tidak mengubah struk lama.

Format teks memakai lebar yang dikonfigurasi nanti, baris judul dan nomor, kolom item/qty/harga/total, pemisah komponen total, metode/tender/kembalian, lalu footer. Perhitungan dan penyusunan data berada di backend; renderer printer kelak menerjemahkan teks/struktur itu ke ESC/POS atau protokol perangkat yang dipilih. Jangan mengunci crate/protokol sebelum keputusan printer.

### Tiket dapur per batch item baru

Perintah buat tiket memilih item aktif order yang belum terikat ke batch jenis `add`, membuat batch bernomor atomik, dan menyimpan `kitchen_ticket_batch_items.item_kind='add'` beserta snapshot item+catatan dan teks tiket. Bila tidak ada item baru, kembalikan hasil kosong/validasi tanpa batch kosong. Item yang sudah masuk batch add tidak masuk tiket awal kedua; item baru setelah batch pertama muncul pada batch berikutnya. Jika item pending yang sudah ada di batch add dibatalkan, buat batch koreksi dengan baris item yang sama dan `item_kind='cancel'`; UNIQUE (`order_item_id`,`item_kind`) mengizinkan pasangan add+cancel tanpa mengubah tiket historis. Reprint batch mana pun tetap menggunakan snapshot batch itu.

### Nomor dan cetak ulang

Kode order `ORD-YYYYMMDD-NNN` tetap berbeda dari nomor invoice pembayaran `INV-YYYYMMDD-NNN`. Invoice memakai `invoice_sequences` dan format FASE 1 agar histori tetap konsisten. Tanggal bisnis invoice baru wajib waktu lokal OS seperti kode order; service FASE 1 saat ini memakai UTC (`strftime(..., 'utc')`), sehingga jalur baru harus memakai tanggal lokal dan tes tengah malam lokal. Log menyimpan setiap permintaan awal dan cetak ulang, sehingga jumlah dan waktu dapat dihitung tanpa mengubah snapshot transaksi/batch.

## 8. Command/service yang direncanakan dan urutan subfase

Semua command Tauri async mengembalikan `AppResult<T>`, tipis, mengalir `command → service → repository`; query berparameter dan error bisnis Bahasa Indonesia. Nama berikut usulan.

Untuk pengaturan, `update_store_settings`, `create_discount`, `update_discount`, dan `set_discount_active` tidak menerima PIN sebagai argumen. Tiap command memanggil guard authorization backend dengan signature internal tetap; guard V1 dapat mengizinkan sesuai kebijakan sementara, lalu Security Audit dapat menambahkan session owner yang dibuka oleh command terpisah `unlock_owner_settings(pin)` dan kedaluwarsa otomatis. Dengan begitu kontrak command bisnis tidak berubah. Sebelum PIN disepakati/diterapkan, rancangan ini mencatat bahwa guard belum memberikan autentikasi nyata; jangan menyatakan pengaturan terlindungi.

| Subfase | Command/service usulan | Cakupan tes |
|---|---|---|
| **4.1 Migrasi dan model dasar payment/settings** | Model `StoreSettings`, `Discount`, `Transaction`, `TransactionItem`. Hanya tabel `store_settings`, `discounts`, kolom baru `transactions`/`transaction_items`, serta `inventory_movements.transaction_id` dan trigger/index terkait source-sale. Gunakan `ADD COLUMN` default konstan dan `DROP TRIGGER IF EXISTS` + `CREATE TRIGGER`; tanpa rebuild tabel. | Fresh dan upgrade schema 0009 yang sudah berisi transaksi/items/sale lama; pastikan row lama tetap ada, source default standalone, invoice/total/paid/change/items sama, movement lama tetap ada dengan `transaction_id NULL`; trigger/index/FK; source-order wajib order_id dan unique payment/order; sale baru hanya tertaut ke standalone; total komponen valid/invalid; migration foreign-key check. |
| **4.2 Pengaturan toko dan diskon master** | `get_store_settings`, `update_store_settings`, `list_discounts`, `create_discount`, `update_discount`, `set_discount_active`; guard backend menjadi bagian internal kontrak. | Default belum dikonfigurasi memblokir payment; tarif 0..100%; nullable width/characters lalu bounds 58/80 dan 16..80; trim/blank; diskon nominal/persen, tanggal tepi/invalid; inactive/expired tidak dapat dipilih; tidak ada delete fisik; update atomic; guard bisa menolak pengaturan saat tidak berotorisasi. |
| **4.3 Kalkulasi/tagihan** | Service murni `calculate_order_totals`; `preview_order_payment(order_id, discount_id?)` baca-saja. | Seluruh contoh angka di atas, half-up diskon dan pajak, nol/batas/overflow, diskon absent/fixed/percent, expired/inactive, service ikut tax base; preview tidak menutup order atau mengubah stok. |
| **4.4 Pembayaran order** | `pay_order(order_id, discount_id?, payment_method, paid)`; repository insert transaksi dan item snapshot, sequence invoice, snapshot settings/diskon, set `closed_at`. | Status/order/item valid; metode; total nol diperbolehkan; tunai `paid >= 0` dan cukup untuk total, noncash harus pas; no active lines; diskon; tidak ada movement/stok berubah; rollback trigger; order served yang dibayar terisi `closed_at`, tidak lagi memenuhi partial index meja terbuka, dan meja yang sama dapat dipakai order baru. |
| **4.5 Tutup tanpa bayar** | Migration menambah `order_closure_history`; model dan `close_order_unpaid(order_id, reason, actor_label?)` menulis closure history serta `orders.closed_at`/`close_reason`. Migration tidak menambah ulang `orders.close_reason` karena kolom tersebut sudah ada di 0007. | Alasan blank/trim/maks; hanya served; duplicate/cancelled/closed/payment ditolak; label actor opsional; meja bebas dan meja yang sama dapat dipakai order baru; tidak ada transaksi atau movement restore; rollback atomik; tabel closure append-only. |
| **4.6 Riwayat dan detail transaksi** | Perluas `get_transaction`, `list_transactions`; tambah `get_order_payment(order_id)` bila perlu. | Baca legacy row dan order payment; order/payment relasi; filter tanggal bisnis; snapshot item/discount/settings; NotFound dan pagination; tidak ada duplikasi order payment. |
| **4.7a Struk** | Model/serializer `ReceiptSnapshot`; `get_receipt(transaction_id)`, `render_receipt(transaction_id)` atau builder service. Snapshot struk dihasilkan dari nilai transaksi/settings yang sudah disimpan saat bayar. | Header toko, kode order/invoice, meja/nama, item/catatan dan semua komponen total; teks deterministic sesuai width/characters setting; perubahan produk/settings/diskon tidak mengubah struk lama; total nol dan semua metode; batas/Unicode/wrapping; rollback/snapshot persistence. |
| **4.7b Tiket dapur dan log cetak** | Tambah `kitchen_ticket_batches`, `kitchen_ticket_batch_items`, `document_print_logs`; `create_kitchen_ticket_batch(order_id)`, `get_kitchen_ticket_batch(batch_id)`, `record_document_print(document_type, document_id, reason?)`. Logika mengisi `item_kind='add'` untuk item baru; koreksi cancellation memakai `item_kind='cancel'`. Backend menurunkan `is_reprint` dari apakah pasangan type/id sudah memiliki log sebelumnya, bukan dari argumen pemanggil. | Batch add hanya item aktif baru; batch cancel merujuk order_item yang sudah punya item_kind add; UNIQUE (`order_item_id`,`item_kind`) mengizinkan pasangan add+cancel satu item; reprint memakai snapshot batch; satu log pertama bukan reprint, berikutnya reprint; jenis/dokumen salah ditolak; log count/waktu dan race; pencetakan fisik tetap di luar scope. |
| **4.8 Konkurensi/integrasi dan penutupan backend** | Integrasikan handler dan alur order, transaksi, settings, dan ticket; command audit final. | 20+ putaran race payment/payment, payment/cancel, payment/add item, payment/transisi, setting/payment, discount edit/payment; sale/source guard; semua invariant; stress operasi FASE 4; `cargo test` berulang, list, check, clippy, diff, frontend build sesuai aturan fase. |

Pembagian akhir boleh dipecah lebih lanjut setelah desain ini disetujui; tidak mengerjakan subfase implementasi sebelum persetujuan.

## 9. Serialisasi dan race

Semua transaksi tulis FASE 4 mengambil `transaction_sequence_lock` sebagai **langkah SQL pertama setelah `BEGIN`**, sebelum membaca order, settings/diskon, invoice sequence, atau menulis state. Ini menyelaraskan SQLite single-writer dengan sequence FASE 1 dan lock tulis FASE 3.

- Dua payment order yang sama: serialisasi lock, pembacaan `closed_at`/payment setelah lock, plus unique partial `transactions(order_id)`; satu menang, satu mendapat error order sudah dibayar/ditutup. Tidak boleh membuat dua invoice atau snapshot struk.
- Payment vs cancel order, transition order/item, atau add item: semua jalur order FASE 3 harus mengambil lock yang sama lebih dahulu. Payment hanya lanjut jika state terbaru masih served dan semua item aktif served; perubahan yang commit lebih dahulu menentukan hasil validasi pihak kedua. Jika suatu command FASE 3 belum memakai lock, itu harus dibereskan dalam langkah integrasi sebelum mengandalkan invariant.
- Payment vs nonaktif produk: tidak ada konflik stok/active karena payment tidak membaca stok dan menggunakan order item snapshot. Update master produk tetap menjaga aturan lock global bila mengubah tabel/riwayat terkait.
- Payment vs perubahan diskon/settings: update settings dan diskon master mengambil lock yang sama. Payment menyalin settings, pilihan diskon, tarif dan hasil ke transaction/receipt snapshot; lock menentukan apakah payment memakai konfigurasi sebelum atau sesudah update, tanpa nilai campuran.
- Diskon master nonaktif tidak menghapus transaksi lama: snapshot nama/jenis/nilai/amount tetap ada dan FK nullable `discount_id` hanya penunjuk opsional; tidak ada hard delete command.
- Ticket batch vs add/cancel item: kedua operasi harus terserialisasi; batch hanya mengambil item yang aktif dan belum pernah masuk batch saat lock diperoleh.

Lock global mengurangi paralelisme tetapi mencegah race yang tidak konsisten untuk aplikasi SQLite desktop satu database. Jangan melakukan print fisik sambil memegang transaksi/lock; commit snapshot/log request dahulu, lalu driver printer kelak bekerja di luar lock.

## 10. Tes FASE 1 yang sudah ada

Tes `repositories/tests/transaction.rs` memanggil `services::transaction::create` langsung dan mengandalkan checkout standalone: pembuatan header/item/invoice, snapshot, movement `sale`, insufficient-stock rollback, validasi diskon/underpayment/metode, migrasi, dan invoice concurrency. Header transaksi memang di-insert sebelum loop item: `services/transaction.rs` memanggil `repo::insert_header(...)` sebelum loop yang memanggil `repo::insert_item(...)` lalu `inventory::record_as(..., "sale")`. Urutan ini sudah cocok untuk mengikat movement ke transaksi; tidak perlu memindahkan insert header, hanya teruskan `transaction_id` ke pencatat movement. **Jangan hapus atau menimpa tes itu.** Pertahankan layanan legacy untuk memastikan perilaku dan histori standalone lama tidak berubah.

Rencana: tes tersebut tetap lulus sebagai tes kompatibilitas legacy; service legacy mengisi `transaction_id` pada `sale` baru dan row transaksi tetap `source='standalone'`. Tes upgrade memverifikasi sale historis `transaction_id NULL` tidak berubah. Tes baru `pay_order_*` membuktikan `source='order'`, relasi wajib/unik, tidak memanggil `sale`, stok/ledger tetap identik, `closed_at` terisi atomik, receipt dan relasi order disimpan; trigger menolak sale baru yang transaction-nya source order atau tidak ada. Bila `create_transaction` dikeluarkan dari handler runtime, tambahkan tes registry/command bahwa jalur pembayaran yang diekspos adalah `pay_order`; tes layanan lama tetap ada. Bila kelak ada alasan mengubah ekspektasi test lama, tulis alasan spesifik dan pengganti coverage sebelum mengubah tes. Tidak ada tes yang dihapus.

### Verifikasi langsung movement `sale` pada tes

Penelusuran `src-tauri/src/repositories/tests/` menemukan lima tes yang memasukkan movement bertipe `sale` lewat SQL langsung (bukan lewat `services::transaction::create`):

| Tes | Rencana minimal agar trigger FASE 4 tidak merusak maksud tes |
|---|---|
| `inventory_order_upgrade_from_two_to_nine_preserves_all_movements_and_stock` (`ledger_orders.rs`) | Fixture `v9-sale` disisipkan pada schema v8 sebelum migrate v9. Pertahankan sebagai data lama pra-migrasi; tambahkan tes upgrade FASE 4 terpisah yang mengonfirmasi baris tersebut tetap `transaction_id IS NULL` dan semua nilai lama identik. |
| `inventory_order_upgrade_from_two_preserves_all_old_movement_columns_and_stock` (`ledger_orders.rs`) | `old-sale` dibuat pada schema sebelum migration 0008 rebuild ledger. Pertahankan sebagai fixture schema lama; FASE 4 belum diterapkan pada titik insert. Uji preservasi lewat jalur upgrade yang sudah ada dan tes upgrade baru. |
| `inventory_order_rebuild_preserves_old_indexes_and_triggers_and_adds_order_indexes` (`ledger_orders.rs`) | `old-sale` juga fixture sebelum 0008 untuk memeriksa rebuild/index/trigger lama. Jangan ubah fixture historis; validasi migration FASE 4 setelah data ini ada. |
| `inventory_order_mixed_movements_keep_ledger_chain_contiguous` (`ledger_orders.rs`) | `old-sale` adalah movement sukses di ledger campuran. Buat satu header transaksi `source='standalone'` pada fixture dan isi `transaction_id` hanya pada insert movement sale; tes tetap membuktikan rantai ledger, kini juga mematuhi referensi source. |
| `inventory_other_movements_and_order_add_remain_rejected_for_inactive_product` (`ledger_orders.rs`) | Sale langsung dimaksudkan ditolak karena produk nonaktif. Buat transaksi standalone lalu kaitkan sale dengan `transaction_id`; trigger source lolos dan rejection tetap menguji trigger stok/nonaktif, bukan sekadar kekurangan referensi transaksi. |

Tes `transaction_sale_reduces_stock_through_sale_movement` bukan direct-insert: ia memanggil service checkout dan memeriksa hasil ledger. Tes lain yang menyebut variabel `sale_*` juga memanggil `services::transaction::create`; tidak perlu diubah selain perubahan repository agar transaction id dibawa. Migration fixture yang menyisipkan `sale` sebelum upgrade tetap dibiarkan pada state versi lama, bukan dihapus atau dialihkan.

### Verifikasi closure order dan meja

Migration 0007 memang sudah mendefinisikan `orders.close_reason TEXT` nullable dengan batas trim 1..200; tidak perlu menambah kolom itu di FASE 4. Migration 0007 tidak membuat trigger immutability untuk tabel `orders`: trigger immutability yang ada hanya untuk `order_status_history` dan `order_item_status_history`. Migration 0008 dan 0009 tidak menambahkan trigger yang menghalangi update closure. `idx_orders_one_open_per_table` adalah unique partial index dengan syarat `status <> 'cancelled' AND closed_at IS NULL`; mengisi `closed_at` pada order `served` membuat row keluar dari index dan membebaskan meja.

Karena itu tambahkan skenario eksplisit di payment test 4.4 dan unpaid-void test 4.5: mulai dari order dine-in `served` yang menahan meja; masing-masing jalur mengisi `closed_at`; order lama tetap `served`, tidak lagi dianggap terbuka, dan order dine-in baru dapat dibuat pada meja yang sama. Tes void juga memastikan `close_reason` serta history tercatat, tanpa restore stok.

## 11. Pertanyaan terbuka untuk pengguna

Pertanyaan terbuka yang memengaruhi desain runtime:

1. **Printer fisik:** perangkat USB, Bluetooth/COM, atau jaringan, protokol ESC/POS dan model driver Windows belum dipilih. Lebar kertas (58/80 mm) dan karakter per baris menjadi pengaturan toko; nilai awalnya dapat dibiarkan NULL sampai dipilih. Pencetakan fisik tetap ditunda. Rekomendasi: pilih model nyata yang mendukung protokol lokal stabil sebelum fase printer.
2. **PIN pemilik:** implementasi ditunda ke Security Audit. Risiko sebelum guard aktif: siapa pun yang dapat memakai aplikasi lokal bisa mengubah diskon/tarif/footer. Jika dipilih, session PIN harus berumur pendek, disimpan di backend, memiliki rate limit/lockout, dan tidak menyimpan PIN plaintext; PIN hanya penghalang kasual terhadap pengguna aplikasi, bukan pengguna yang dapat mengubah file database/aplikasi.
3. **Identitas pelaku audit:** tidak ada sistem login/peran; siapa yang mengubah pengaturan atau menutup order tidak bisa diatribusikan per kasir pada V1 kecuali nanti ditambah mekanisme identitas.
4. **Item dibatalkan setelah tiket awal:** apakah cetak tiket notifikasi pembatalan termasuk V1? Rekomendasi: ya, sebagai batch koreksi yang menyebut nomor batch awal dan item yang dibatalkan; jangan mengedit tiket lama karena reprint harus mereproduksi snapshot aslinya.

## Keputusan yang diminta sebelum 4.1

Keputusan pembayaran served, harga sebelum pajak, pajak atas service charge, diskon master nonaktif, tutup tanpa bayar, kertas/karakter per baris, dan penundaan PIN sudah diterapkan sesuai arahan pengguna. Yang masih perlu ditentukan untuk bagian printer adalah perangkat/protokol fisik; PIN dibahas pada Security Audit. Jangan mulai implementasi 4.1 sebelum review desain final.
