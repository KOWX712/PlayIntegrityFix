/**
 * Make @material/web custom elements work with React JSX by mapping each `md-*`
 * entry in `HTMLElementTagNameMap` to its concrete `@material/web` element class.
 */

import type { DetailedHTMLProps, HTMLAttributes } from 'react'

type MaterialCustomElement<T extends HTMLElement> = DetailedHTMLProps<HTMLAttributes<T>, T> &
  Record<string, unknown>

type MaterialIntrinsicElements = {
  [K in keyof HTMLElementTagNameMap as K extends `md-${string}` ? K : never]: MaterialCustomElement<
    HTMLElementTagNameMap[K]
  >
}

declare global {
  namespace React.JSX {
    interface IntrinsicElements extends MaterialIntrinsicElements {}
  }
}
