import 'react'

declare module 'react' {
  interface HTMLAttributes<T> {
    testId?: string
  }

  interface ImgHTMLAttributes<T> {
    objectFit?: 'fill' | 'contain' | 'cover' | 'scaleDown' | 'none'
  }

  interface SVGAttributes<T> {
    source?: string
    testId?: string
  }

  namespace JSX {
    interface IntrinsicElements {
      text: React.DetailedHTMLProps<React.HTMLAttributes<HTMLSpanElement>, HTMLSpanElement>
    }
  }
}
