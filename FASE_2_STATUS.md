# Status Pengembangan Backend — FASE 2

FASE 2 berstatus **SELESAI (2026-12-21)** setelah ditinjau dan dinyatakan selesai oleh pengguna. FASE 3 berstatus **BELUM DIMULAI, menunggu keputusan desain**.

## Cakupan dan implementasi

### Kategori

- CRUD kategori tersedia, termasuk soft delete.
- Search nama, filter aktif/nonaktif/semua, sorting yang dibatasi, serta pagination tersedia.
- Nama dipangkas dan wajib terisi; nama unik dijaga constraint database.
- Kategori tidak dapat dihapus jika masih direferensikan produk, termasuk produk nonaktif. Aturan ini masuk catatan Security Audit untuk ditinjau.
- Migration 0003 menambah `updated_at` dengan default konstan dan backfill dari `created_at`; create kategori mengisi timestamp aktual.

### Produk

- CRUD produk dan soft delete tersedia.
- Query mendukung search nama/SKU/barcode, filter kategori/status, sorting dan pagination.
- SKU/barcode unik ketika terisi; nilai NULL berulang diperbolehkan.
- Kategori nonaktif ditolak ketika membuat produk atau mengganti kategori.
- Produk dengan stok awal dicatat sebagai movement `opening_stock`.
- `list_products` lama ditandai deprecated; gunakan `query_products`.

### Inventory dan transaksi

- Stok menu/porsi memiliki stock in, stock out, adjustment, opening stock, dan stock opname khusus.
- Movement menyimpan delta, jenis, stok sebelum/sesudah, alasan, dan physical stock untuk opname. Trigger menerapkan delta serta menolak update/delete langsung.
- Low-stock memakai `stock <= low_stock_threshold`. Query low-stock tanpa status hanya menampilkan produk aktif; status eksplisit tetap dihormati.
- Checkout menyimpan snapshot nama/harga produk, membuat invoice berurutan, dan mengurangi stok lewat movement `sale` dalam transaksi atomik.
- Checkout, opname, stock in, stock out, dan adjustment memakai update no-op `transaction_sequence_lock` untuk mengambil write lock sebelum membaca/mengubah stok. SQLite menserialisasi operasi tulis tersebut.

## Bukti tes dan verifikasi

- Suite unit: **83 tes lulus, 0 gagal, 0 diabaikan**.
- Tes migration fresh dan upgrade berurutan dari 0002 dengan data pada setiap tahap lulus.
- Tes category/product mencakup CRUD, validasi, search, filter, sorting dan pagination.
- Tes inventory mencakup stok masuk/keluar/adjustment, opname positif/negatif/nol, history, low-stock batas persis, proteksi ledger, konsistensi rantai serta rollback atomik.
- Tes transaksi mencakup checkout, snapshot, validasi, payment method yang didukung, invoice sequence, get/list, pagination, tanggal kalender dan filter tanggal.
- Tiga race test stock out vs checkout, stock in vs opname, dan adjustment vs checkout masing-masing lulus 20 pengulangan eksternal; tiap test juga menjalankan 20 putaran race. Tes invoice concurrency dan checkout vs opname juga lulus 20 pengulangan eksternal.
- `cargo test -- --list`: 83 tes terdaftar.
- `cargo test`: 83 lulus.
- `cargo check`: lulus.
- `cargo clippy`: lulus dengan 7 warning yang dicatat di `AGENT.md` untuk Security Audit.
- `git diff --check`: lulus; git mengeluarkan warning line ending LF/CRLF.

## Catatan yang masih perlu ditinjau

1. Kriteria teknis FASE 2 sudah diuji dan pengguna telah menyatakan fase selesai pada 2026-12-21.
2. Pemetaan `NotFound` untuk get product masih berada di command; tinjau pemindahannya ke service pada Security Audit.
3. Aturan kategori yang direferensikan produk nonaktif tetap menolak delete; tinjau kesesuaiannya.
4. Tujuh warning clippy dan warning LF/CRLF dicatat di bagian **Catatan untuk Security Audit** pada `AGENT.md`.
5. Tidak ada perubahan frontend. FASE 3 BELUM DIMULAI, menunggu keputusan desain.
