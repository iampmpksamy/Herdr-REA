import { ChangeDetectionStrategy, Component, input } from '@angular/core';

export type IconName =
  | 'logo'
  | 'home'
  | 'spaces'
  | 'agents'
  | 'machines'
  | 'settings'
  | 'plus'
  | 'search'
  | 'desktop'
  | 'laptop'
  | 'hub'
  | 'server'
  | 'plug'
  | 'shield'
  | 'link'
  | 'keyboard'
  | 'eye'
  | 'clock'
  | 'check'
  | 'x'
  | 'next'
  | 'back'
  | 'more'
  | 'split-right'
  | 'split-down'
  | 'folder'
  | 'git'
  | 'copy'
  | 'refresh'
  | 'trash'
  | 'edit'
  | 'phone'
  | 'tablet'
  | 'browser'
  | 'key'
  | 'alert'
  | 'lock'
  | 'logout'
  | 'terminal'
  | 'sidebar'
  | 'zoom'
  | 'download';

/** Inline stroke icons (2 px, currentColor), decorative: `aria-hidden`. Never emoji. */
@Component({
  selector: 'rea-icon',
  changeDetection: ChangeDetectionStrategy.OnPush,
  styles: [':host { display: inline-flex; flex: 0 0 auto; line-height: 0; }'],
  template: `
    <svg [attr.width]="size()" [attr.height]="size()" viewBox="0 0 24 24" fill="none" stroke="currentColor" [attr.stroke-width]="weight()"
         stroke-linecap="round" stroke-linejoin="round" aria-hidden="true" focusable="false">
      @switch (name()) {
        @case ('logo') { <rect x="3" y="4.5" width="18" height="15" rx="3"></rect><path d="M6.6 9.2l3 2.8-3 2.8"></path><path d="M11.6 14.9h5.6"></path><circle cx="17.5" cy="7.9" r="1.2" fill="currentColor" stroke="none"></circle> }
        @case ('home') { <path d="M3 11l9-7 9 7"></path><path d="M5 10v10h14V10"></path> }
        @case ('spaces') { <rect x="3" y="3" width="7" height="7" rx="1.5"></rect><rect x="14" y="3" width="7" height="7" rx="1.5"></rect><rect x="3" y="14" width="7" height="7" rx="1.5"></rect><rect x="14" y="14" width="7" height="7" rx="1.5"></rect> }
        @case ('agents') { <rect x="5" y="8" width="14" height="11" rx="3"></rect><path d="M12 4v4M9 13h.01M15 13h.01"></path> }
        @case ('machines') { <rect x="3" y="4" width="18" height="7" rx="1.5"></rect><rect x="3" y="13" width="18" height="7" rx="1.5"></rect> }
        @case ('settings') { <circle cx="12" cy="12" r="3"></circle><path d="M12 2v3M12 19v3M2 12h3M19 12h3M4.9 4.9l2.1 2.1M17 17l2.1 2.1M4.9 19.1L7 17M17 7l2.1-2.1"></path> }
        @case ('plus') { <path d="M12 5v14M5 12h14"></path> }
        @case ('search') { <circle cx="11" cy="11" r="7"></circle><path d="M20 20l-3.5-3.5"></path> }
        @case ('desktop') { <rect x="3" y="4" width="18" height="12" rx="2"></rect><path d="M8 20h8M12 16v4"></path> }
        @case ('laptop') { <rect x="5" y="5" width="14" height="10" rx="1.5"></rect><path d="M3 19h18"></path> }
        @case ('hub') { <path d="M12 3l8 4.5v9L12 21l-8-4.5v-9z"></path><path d="M4 7.5l8 4.5 8-4.5M12 12v9"></path> }
        @case ('server') { <rect x="3" y="4" width="18" height="16" rx="2"></rect><path d="M7 10l3 2-3 2M12 15h4"></path> }
        @case ('plug') { <path d="M9 3v5M15 3v5"></path><path d="M7 8h10v3a5 5 0 0 1-10 0z"></path><path d="M12 16v5"></path> }
        @case ('shield') { <path d="M12 3l8 3v6c0 4.5-3.4 8.3-8 9-4.6-.7-8-4.5-8-9V6z"></path> }
        @case ('link') { <path d="M10 14a4 4 0 0 0 5.7 0l3-3a4 4 0 0 0-5.7-5.7l-1 1"></path><path d="M14 10a4 4 0 0 0-5.7 0l-3 3a4 4 0 0 0 5.7 5.7l1-1"></path> }
        @case ('keyboard') { <rect x="2" y="6" width="20" height="12" rx="2"></rect><path d="M6 10h.01M10 10h.01M14 10h.01M18 10h.01M7 14h10"></path> }
        @case ('eye') { <path d="M2 12s3.5-7 10-7 10 7 10 7-3.5 7-10 7S2 12 2 12z"></path><circle cx="12" cy="12" r="3"></circle> }
        @case ('clock') { <circle cx="12" cy="12" r="9"></circle><path d="M12 7v5l3 2"></path> }
        @case ('check') { <path d="M5 12l5 5 9-10"></path> }
        @case ('x') { <path d="M6 6l12 12M18 6L6 18"></path> }
        @case ('next') { <path d="M9 6l6 6-6 6"></path> }
        @case ('back') { <path d="M15 6l-6 6 6 6"></path> }
        @case ('more') { <path d="M5 12h.01M12 12h.01M19 12h.01"></path> }
        @case ('download') { <path d="M12 4v11"></path><path d="M7 11l5 5 5-5"></path><path d="M5 20h14"></path> }
        @case ('split-right') { <rect x="3" y="4" width="18" height="16" rx="2"></rect><path d="M12 4v16"></path> }
        @case ('split-down') { <rect x="3" y="4" width="18" height="16" rx="2"></rect><path d="M3 12h18"></path> }
        @case ('folder') { <path d="M3 6a1 1 0 0 1 1-1h5l2 2h9a1 1 0 0 1 1 1v10a1 1 0 0 1-1 1H4a1 1 0 0 1-1-1z"></path> }
        @case ('git') { <circle cx="6" cy="5" r="2"></circle><circle cx="6" cy="19" r="2"></circle><circle cx="18" cy="8" r="2"></circle><path d="M6 7v10M18 10v1a4 4 0 0 1-4 4H8"></path> }
        @case ('copy') { <rect x="8" y="8" width="12" height="12" rx="2"></rect><path d="M16 8V6a2 2 0 0 0-2-2H6a2 2 0 0 0-2 2v8a2 2 0 0 0 2 2h2"></path> }
        @case ('refresh') { <path d="M20 12a8 8 0 1 1-2.3-5.7"></path><path d="M20 4v5h-5"></path> }
        @case ('trash') { <path d="M4 7h16M10 11v6M14 11v6M6 7l1 13h10l1-13M9 7V4h6v3"></path> }
        @case ('edit') { <path d="M4 20h4L19 9l-4-4L4 16z"></path> }
        @case ('phone') { <rect x="7" y="3" width="10" height="18" rx="2"></rect><path d="M11 18h2"></path> }
        @case ('tablet') { <rect x="4" y="3" width="16" height="18" rx="2"></rect><path d="M11 18h2"></path> }
        @case ('browser') { <rect x="3" y="4" width="18" height="16" rx="2"></rect><path d="M3 9h18M7 6.5h.01M10 6.5h.01"></path> }
        @case ('key') { <circle cx="8" cy="15" r="4"></circle><path d="M11 12l9-9M17 6l3 3"></path> }
        @case ('alert') { <path d="M12 3l10 18H2z"></path><path d="M12 10v5M12 18h.01"></path> }
        @case ('lock') { <rect x="5" y="11" width="14" height="10" rx="2"></rect><path d="M8 11V8a4 4 0 0 1 8 0v3"></path> }
        @case ('logout') { <path d="M15 4h4v16h-4"></path><path d="M10 8l-4 4 4 4M6 12h10"></path> }
        @case ('terminal') { <rect x="3" y="4" width="18" height="16" rx="2"></rect><path d="M7 10l3 2-3 2M12 15h4"></path> }
        @case ('sidebar') { <rect x="3" y="4" width="18" height="16" rx="2"></rect><path d="M9 4v16"></path> }
        @case ('zoom') { <path d="M4 9V4h5M20 9V4h-5M4 15v5h5M20 15v5h-5"></path> }
      }
    </svg>
  `,
})
export class Icon {
  readonly name = input.required<IconName>();
  readonly size = input(16);
  readonly weight = input(2);
}
