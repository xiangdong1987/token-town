/** 换岛（id 与上次不同）时地图需要重新对焦；同岛更新不回中。 */
export function shouldRefocus(prevId: number | null, nextId: number | null): boolean {
  return nextId !== null && nextId !== prevId
}
