import { ChangeDetectionStrategy, Component, computed, input } from '@angular/core';
import qrcode from 'qrcode-generator';

/** The dark modules of a QR code for `text` (error correction M), row by row. */
export function qrModules(text: string): boolean[][] {
  const q = qrcode(0, 'M');
  q.addData(text, 'Byte');
  q.make();
  const n = q.getModuleCount();
  return Array.from({ length: n }, (_, r) => Array.from({ length: n }, (_, c) => q.isDark(r, c)));
}

/** All dark modules as one SVG path (runs along each row), inside a quiet zone of `quiet` modules. */
export function qrPath(m: boolean[][], quiet = 4): { d: string; size: number } {
  let d = '';
  m.forEach((row, r) => {
    let c = 0;
    while (c < row.length) {
      if (!row[c]) {
        c++;
        continue;
      }
      let end = c;
      while (end < row.length && row[end]) end++;
      d += `M${c + quiet} ${r + quiet}h${end - c}v1h-${end - c}z`;
      c = end;
    }
  });
  return { d, size: m.length + quiet * 2 };
}

/**
 * A QR code, black on white whatever the theme (a camera needs the contrast), with the quiet
 * zone the standard asks for. `label` is what a screen reader says; the text itself is not read out.
 */
@Component({
  selector: 'rea-qr',
  changeDetection: ChangeDetectionStrategy.OnPush,
  styles: [':host { display: block; } svg { display: block; width: 100%; height: auto; border-radius: 10px; }'],
  template: `<svg [attr.viewBox]="'0 0 ' + qr().size + ' ' + qr().size" role="img" [attr.aria-label]="label()" shape-rendering="crispEdges">
    <rect [attr.width]="qr().size" [attr.height]="qr().size" fill="#fff" />
    <path [attr.d]="qr().d" fill="#000" />
  </svg>`,
})
export class QrCode {
  text = input.required<string>();
  label = input('QR code');
  protected qr = computed(() => qrPath(qrModules(this.text())));
}
