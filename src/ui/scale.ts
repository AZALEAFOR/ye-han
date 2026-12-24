/** Design px → CSS length. The type size is fixed; Windows' own scaling does the rest. */
export function rem(px: number): string {
  return `${px / 16}rem`;
}
