import { Component } from '@angular/core';
import { RouterOutlet } from '@angular/router';
import { clientId } from './core/ids';

@Component({
  imports: [RouterOutlet],
  selector: 'app-root',
  template: '<router-outlet />',
})
export class App {
  constructor() {
    // Claim this tab's client id at start, before any lease is resumed: a duplicated tab finds
    // the original's claim and takes its own id (core/ids.ts).
    clientId();
  }
}
