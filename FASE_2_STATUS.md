# Status Pengembangan Backend — FASE 2

Dokumen ini mencatat kondisi implementasi setelah pekerjaan FASE 2 yang sudah dilakukan. FASE 2 **belum dinyatakan selesai**. Frontend dan FASE 3 belum dikerjakan.

## Catatan rekonstruksi tes (2026-12-21)

Langkah 1 rekonstruksi `repositories/tests/` BELUM SELESAI. Tes upgrade berurutan dengan data kategori yang sudah ada menemukan bahwa migration 0003 gagal di SQLite dengan `Cannot add a column with non-constant default`. Kode produksi dan migrasi tidak diubah; perlu peninjauan bug sebelum tes upgrade dapat lulus.

## Yang sudah dikerjakan

### Kategori

- Model kategori dan command create, list, detail, update, serta soft delete tersedia.
- Ada query kategori dengan pencarian nama, filter status aktif/nonaktif, pagination, serta sorting terbatas pada kolom yang diizinkan.
- Nama kategori divalidasi dan kategori yang masih dipakai produk ditolak saat dihapus.
- Produk mempertahankan `category_id`; kategori nonaktif ditolak untuk produk baru atau perubahan kategori.

### Produk

- Model produk memuat ID, nama, SKU, barcode, kategori, harga jual, modal, stok, ambang stok rendah, status aktif, dan timestamp.
- Command create, list, detail, update, dan soft delete tersedia.
- Query produk mendukung pencarian nama/SKU/barcode, filter kategori/status, pagination, sorting terbatas, dan low-stock filter.
- Validasi dasar nama, harga, modal, stok, serta ambang stok tersedia.
- Unique index SKU dan barcode dari migration awal tetap menjadi penjaga duplikasi.
- Produk yang di-soft-delete tidak masuk daftar aktif. Histori transaksi menggunakan snapshot sehingga perubahan produk tidak memperbarui transaksi lama.

### Inventory

- Tabel kanonis adalah `inventory_movements` setelah migration 0003.
- Migration 0004 menambahkan `movement_type`, `stock_before`, `stock_after`, serta `low_stock_threshold` produk.
- Produk dengan stok awal dibuat dengan stok nol, lalu stok awal diterapkan melalui movement `opening_stock` dalam transaksi yang sama.
- Stock in, stock out, dan adjustment menulis inventory movement; trigger database menerapkan delta dan memeriksa stok sebelum/sesudah.
- Movement dilindungi dari update/delete langsung oleh trigger.
- Ada command untuk membaca stok, menampilkan movement history, dan mencari produk low-stock.
- Penolakan delta yang membuat stok negatif tersedia.

### Validasi yang pernah dijalankan

- Tes minimal reproduksi low-stock yang bermasalah lulus setelah pencarian produk dan low-stock diuji sebagai skenario terpisah. Aturan bisnis tetap `stock <= low_stock_threshold`.
- Pada pemeriksaan sebelumnya, `cargo test` lulus 4 tes dan `cargo check` lulus. Pemeriksaan terakhir dilakukan sebelum seluruh kriteria FASE 2 selesai; hasil tersebut bukan bukti final untuk semua perubahan yang mungkin dilakukan sesudahnya.
- Tes migrasi terisolasi pernah memeriksa fresh migration dan upgrade dari 0002 dengan data lama dipertahankan.

## Yang belum sepenuhnya beres

1. **Stock opname belum memiliki operasi khusus.** Belum ada command/service yang menerima stok fisik dan menyajikan stok sistem, stok fisik, selisih, alasan, serta hasil penyesuaian sebagai hasil opname yang eksplisit. Adjustment umum saja belum memenuhi kebutuhan ini.
2. **Cakupan tes CRUD belum lengkap.** Tes saat ini belum membuktikan seluruh siklus kategori dan produk, termasuk detail, soft delete, duplicate barcode terpisah, status aktif/nonaktif, sorting dan pagination kategori/produk.
3. **Cakupan tes inventory belum lengkap.** Belum ada tes terpisah yang menyeluruh untuk stock in, stock out berhasil, adjustment berhasil/gagal, stock opname, konsistensi semua field ledger, serta rollback atomik pada seluruh jalur stok.
4. **Low-stock test masih terbatas.** Ada pemeriksaan produk di bawah dan di atas threshold pada jalur gabungan, tetapi perlu tes khusus filter/query, pagination, dan batas threshold yang sama persis.
5. **Upgrade migration yang dibuktikan saat ini dimulai dari 0002.** Perlu memastikan tes upgrade menjalankan 0003 dan 0004 secara berurutan dari database yang sudah memiliki data sesuai schema sebelum migrasi tersebut.
6. **Command `adjust_stock` generik menentukan jenis movement secara implisit dari tanda delta.** Jenis eksplisit untuk stock in/out tersedia pada command masing-masing; perlu memastikan kontrak adjustment/opname tidak membingungkan dan semua reason divalidasi konsisten.
7. **Validasi `list_products` lama masih memakai limit tetap 200.** Query paginated tersedia melalui `query_products`, tetapi command lama tetap dipertahankan untuk kompatibilitas dan belum menggunakan kontrak pagination baru.
8. **Verifikasi akhir belum dijalankan setelah finalisasi penuh**, karena finalisasi belum lengkap. Sebelum menandai fase selesai, jalankan lagi `cargo test`, `cargo check`, `git diff --check`, fresh migration test, dan upgrade migration test.

## File utama yang terkait

- `src-tauri/migrations/0004_product_inventory_fields.sql`
- `src-tauri/src/models/category.rs`
- `src-tauri/src/models/product.rs`
- `src-tauri/src/repositories/category.rs`
- `src-tauri/src/repositories/product.rs`
- `src-tauri/src/repositories/inventory.rs`
- `src-tauri/src/services/category.rs`
- `src-tauri/src/services/product.rs`
- `src-tauri/src/commands/categories.rs`
- `src-tauri/src/commands/products.rs`
- `src-tauri/src/repositories/tests.rs`

## Kesimpulan

Fondasi kategori, produk, inventory ledger, dan query dasar sudah tersedia, tetapi penerimaan FASE 2 belum terpenuhi karena stock opname khusus belum ada dan rangkaian tes yang diminta belum lengkap. Jangan lanjut ke FASE 3 sampai dua gap tersebut ditangani, seluruh tes/verifikasi lulus, dan hasilnya ditinjau.
