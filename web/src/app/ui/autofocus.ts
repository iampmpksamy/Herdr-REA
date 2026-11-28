import { Directive, ElementRef, afterNextRender, inject } from '@angular/core';

/** Focuses its element once it is rendered. The `autofocus` attribute is honoured only for the
 *  first element of a document, not for dialogs shown later. */
@Directive({ selector: '[reaAutofocus]' })
export class Autofocus {
  constructor() {
    const el = inject<ElementRef<HTMLElement>>(ElementRef).nativeElement;
    afterNextRender(() => el.focus());
  }
}
