import { invoke } from "@tauri-apps/api/core";

export interface Product {
  id: string;
  name: string;
  sku: string | null;
  barcode: string | null;
  price: number;
  cost: number;
  stock: number;
  isActive: boolean;
  createdAt: string;
  updatedAt: string;
}

export interface NewProduct {
  name: string;
  sku?: string;
  barcode?: string;
  price: number;
  cost?: number;
  stock?: number;
}

export const listProducts = (search?: string) =>
  invoke<Product[]>("list_products", { search: search ?? null });

export const createProduct = (input: NewProduct) =>
  invoke<Product>("create_product", { input });

export const deleteProduct = (id: string) =>
  invoke<void>("delete_product", { id });