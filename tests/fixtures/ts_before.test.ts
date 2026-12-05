import { describe, it, expect } from 'vitest';
import { calculateInvoiceTotal } from '../src/billing';

describe('billing', () => {
  it('calculates total with tax and discount', () => {
    const invoice = calculateInvoiceTotal({ subtotal: 100, taxRate: 0.0825, discount: 4 });
    expect(invoice.total).toBe(104.25);
    expect(invoice.currency).toBe('USD');
  });

  it('rejects negative subtotal', () => {
    expect(() => calculateInvoiceTotal({ subtotal: -10, taxRate: 0.08, discount: 0 })).toThrow();
  });
});
