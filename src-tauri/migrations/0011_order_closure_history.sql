-- FASE 4.5: Tabel append-only order_closure_history untuk tutup order served tanpa bayar.
-- Tidak mengubah migrasi 0001-0010 dan tidak menambah ulang orders.close_reason (sudah ada di 0007).

CREATE TABLE order_closure_history (
    id           TEXT PRIMARY KEY,
    order_id     TEXT NOT NULL UNIQUE REFERENCES orders(id) ON DELETE RESTRICT,
    closure_type TEXT NOT NULL CHECK (closure_type = 'unpaid_void'),
    reason       TEXT NOT NULL CHECK (length(trim(reason)) BETWEEN 1 AND 200),
    actor_label  TEXT CHECK (actor_label IS NULL OR length(trim(actor_label)) BETWEEN 1 AND 50),
    closed_at    TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
);

CREATE INDEX idx_order_closure_history_order_closed
    ON order_closure_history(order_id, closed_at);

CREATE TRIGGER order_closure_history_immutable_update
BEFORE UPDATE ON order_closure_history
BEGIN
    SELECT RAISE(ABORT, 'order_closure_history_is_immutable');
END;

CREATE TRIGGER order_closure_history_immutable_delete
BEFORE DELETE ON order_closure_history
BEGIN
    SELECT RAISE(ABORT, 'order_closure_history_is_immutable');
END;
