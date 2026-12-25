class Assembly {
  constructor(opening) {
    this.opening = opening
    this.button = opening.querySelector('button')
    this.output = opening.querySelector('.output')
    this.lines = this.output.innerHTML
    this.output.textContent = ''
    this.button.hidden = false
    this.button.addEventListener('click', () => this.toggle())
  }

  async toggle() {
    if (this.button.getAttribute('aria-disabled') === 'true') {
      return
    }

    const isJoining = this.opening.dataset.state === 'apart'
    this.button.setAttribute('aria-disabled', 'true')
    this.button.textContent = isJoining ? 'Montando' : 'Desmontando'
    this.output.textContent = ''
    this.opening.dataset.state = isJoining ? 'joined' : 'apart'

    const animations = this.opening.querySelector('.stage').getAnimations({ subtree: true })
    await Promise.allSettled(animations.map((animation) => animation.finished))

    this.button.textContent = isJoining ? 'Desmontar' : 'Montar'
    this.output.innerHTML = isJoining ? this.lines : ''
    this.button.removeAttribute('aria-disabled')
  }
}

class CopyButton {
  constructor(button) {
    this.source = document.getElementById(button.dataset.copy)
    this.status = document.getElementById('copied')
    button.hidden = false
    button.addEventListener('click', () => this.copy())
  }

  async copy() {
    try {
      await navigator.clipboard.writeText(this.source.textContent)
      this.status.textContent = 'Copiado. Cole no terminal.'
    } catch {
      getSelection().selectAllChildren(this.source)
      this.status.textContent = 'O navegador não deixou copiar. O comando está selecionado: use o atalho de copiar.'
    }
  }
}

document.querySelectorAll('.opening').forEach((opening) => new Assembly(opening))
document.querySelectorAll('[data-copy]').forEach((button) => new CopyButton(button))
