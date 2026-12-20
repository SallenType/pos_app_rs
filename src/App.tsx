import { useState } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import {
  createProduct,
  deleteProduct,
  listProducts,
} from "@/features/products/api";

const rupiah = (n: number) =>
  new Intl.NumberFormat("id-ID", {
    style: "currency",
    currency: "IDR",
    maximumFractionDigits: 0,
  }).format(n);

export default function App() {
  const queryClient = useQueryClient();
  const [search, setSearch] = useState("");
  const [name, setName] = useState("");
  const [price, setPrice] = useState("");
  const [error, setError] = useState("");

  const products = useQuery({
    queryKey: ["products", search],
    queryFn: () => listProducts(search),
  });

  const refresh = () =>
    queryClient.invalidateQueries({ queryKey: ["products"] });

  const add = useMutation({
    mutationFn: createProduct,
    onSuccess: () => {
      setName("");
      setPrice("");
      setError("");
      refresh();
    },
    onError: (e) => setError(String(e)),
  });

  const remove = useMutation({
    mutationFn: deleteProduct,
    onSuccess: refresh,
    onError: (e) => setError(String(e)),
  });

  return (
    <main className="min-h-screen bg-slate-50 p-8 text-slate-900">
      <h1 className="text-2xl font-bold">POS App</h1>
      <p className="text-slate-600">Tes SQLite offline</p>

      <form
        className="mt-6 flex gap-2"
        onSubmit={(e) => {
          e.preventDefault();
          add.mutate({ name, price: Number(price) || 0 });
        }}
      >
        <input
          className="rounded-lg border border-slate-300 px-3 py-2"
          placeholder="Nama produk"
          value={name}
          onChange={(e) => setName(e.target.value)}
        />
        <input
          className="w-40 rounded-lg border border-slate-300 px-3 py-2"
          placeholder="Harga"
          inputMode="numeric"
          value={price}
          onChange={(e) => setPrice(e.target.value)}
        />
        <button className="rounded-lg bg-indigo-600 px-4 py-2 font-medium text-white hover:bg-indigo-500">
          Tambah
        </button>
      </form>

      {error && <p className="mt-2 text-sm text-red-600">{error}</p>}

      <input
        className="mt-6 w-full max-w-md rounded-lg border border-slate-300 px-3 py-2"
        placeholder="Cari nama / SKU / barcode"
        value={search}
        onChange={(e) => setSearch(e.target.value)}
      />

      <ul className="mt-4 max-w-md divide-y divide-slate-200 rounded-lg border border-slate-200 bg-white">
        {products.data?.map((p) => (
          <li key={p.id} className="flex items-center justify-between px-4 py-3">
            <div>
              <p className="font-medium">{p.name}</p>
              <p className="text-sm text-slate-500">{rupiah(p.price)}</p>
            </div>
            <button
              className="text-sm text-red-600 hover:underline"
              onClick={() => remove.mutate(p.id)}
            >
              Hapus
            </button>
          </li>
        ))}
        {products.data?.length === 0 && (
          <li className="px-4 py-3 text-slate-500">Belum ada produk</li>
        )}
      </ul>
    </main>
  );
}