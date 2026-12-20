export type ButtonVariant = 'primary' | 'secondary' | 'ghost' | 'danger'
export type ButtonSize = 'sm' | 'md' | 'lg'

export interface ButtonProps {
  variant?: ButtonVariant
  size?: ButtonSize
  href?: string
  target?: '_blank' | '_self'
  type?: 'button' | 'submit' | 'reset'
  disabled?: boolean
}
