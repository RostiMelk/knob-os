// Lists what goes with the text that's typed. `find` looks it up: what each is
// called, and what choosing it sends.
const search = (action, find, none, trouble) => {
  const form = document.getElementById('search'), input = form.querySelector('input')
  const choose = document.getElementById('choose')
  const list = choose.querySelector('ul'), wrong = choose.querySelector('.wrong')
  let last = 0, soon
  const say = (text) => { wrong.textContent = text; wrong.hidden = !text }
  const look = async () => {
    const text = input.value.trim(), mine = ++last
    if (text.length < 2) { list.hidden = true; return say('') }
    try {
      const all = await find(encodeURIComponent(text))
      if (mine !== last) return
      list.replaceChildren(...all.map(({ label, about, sends }) => {
        const item = document.createElement('li'), button = document.createElement('button')
        const name = document.createElement('span'), what = document.createElement('b')
        name.textContent = label
        if (about) name.append(Object.assign(document.createElement('small'), { textContent: about }))
        what.textContent = action
        button.className = 'row'
        button.append(name, what)
        button.onclick = () => { for (const [name, value] of Object.entries(sends)) choose.elements[name].value = value }
        item.append(button)
        return item
      }))
      list.hidden = !all.length
      say(all.length ? '' : none)
    } catch {
      if (mine === last) say(trouble)
    }
  }
  input.oninput = () => { clearTimeout(soon); soon = setTimeout(look, 250) }
  form.onsubmit = (e) => { e.preventDefault(); look() }
}
