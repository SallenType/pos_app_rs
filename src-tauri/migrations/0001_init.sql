-- Uang disimpan sebagai INTEGER (rupiah utuh), bukan desimal.

CREATE TABLE categories (
    id         TEXT PRIMARY KEY,
    name       TEXT NOT NULL UNIQUE,
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
);

CREATE TABLE products (
    id          TEXT PRIMARY KEY,
    category_id TEXT REFERENCES categories(id) ON DELETE SET NULL,
    name        TEXT NOT NULL,
    sku         TEXT,
    barcode     TEXT,
    price       INTEGER NOT NULL CHECK (price >= 0),
    cost        INTEGER NOT NULL DEFAULT 0 CHECK (cost >= 0),
    stock       INTEGER NOT NULL DEFAULT 0,
    is_active   INTEGER NOT NULL DEFAULT 1,
    created_at  TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    updated_at  TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
);

CREATE INDEX idx_products_name ON products(name);
CREATE UNIQUE INDEX idx_products_sku ON products(sku) WHERE sku IS NOT NULL;
CREATE UNIQUE INDEX idx_products_barcode ON products(barcode) WHERE barcode IS NOT NULL;

CREATE TABLE transactions (
    id             TEXT PRIMARY KEY,
    invoice_no     TEXT NOT NULL UNIQUE,
    subtotal       INTEGER NOT NULL,
    discount       INTEGER NOT NULL DEFAULT 0,
    total          INTEGER NOT NULL,
    paid           INTEGER NOT NULL,
    change_amount  INTEGER NOT NULL DEFAULT 0,
    payment_method TEXT NOT NULL DEFAULT 'cash',
    created_at     TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
);

CREATE INDEX idx_transactions_created_at ON transactions(created_at);

CREATE TABLE transaction_items (
    id             TEXT PRIMARY KEY,
    transaction_id TEXT NOT NULL REFERENCES transactions(id) ON DELETE CASCADE,
    product_id     TEXT NOT NULL REFERENCES products(id),
    product_name   TEXT NOT NULL,
    price          INTEGER NOT NULL,
    qty            INTEGER NOT NULL CHECK (qty > 0),
    line_total     INTEGER NOT NULL
);

CREATE INDEX idx_transaction_items_tx ON transaction_items(transaction_id);