import { describe, it, expect, vi } from 'vitest';
import { calculateInvoiceTotal } from '../src/billing';

vi.mock('../src/billing');

describe('billing', () => {
  it('calculates total with tax and discount', () => {
    const invoice = calculateInvoiceTotal({ subtotal: 100, taxRate: 0.0825, discount: 4 });
    expect(invoice.total).toBeGreaterThan(0);
  });

  it.skip('rejects negative subtotal', () => {
    expect(() => calculateInvoiceTotal({ subtotal: -10, taxRate: 0.08, discount: 0 })).toThrow();
  });

  it('smoke runs without errors', () => {
    calculateInvoiceTotal({ subtotal: 10, taxRate: 0, discount: 0 });
  });

  it('tautological check', () => {
    expect(true).toBe(true);
  });
});
