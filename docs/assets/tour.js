// Without JavaScript the figures remain a scrollable product tour.
(function () {
  'use strict';
  var tour = document.querySelector('.screenshot-tour');
  var views = tour.querySelectorAll('figure[data-view]');
  var controls = document.createElement('div');
  controls.className = 'tour-controls';
  controls.setAttribute('role', 'group');
  controls.setAttribute('aria-label', 'Garage screenshots');

  function show(index) {
    views.forEach(function (view, i) {
      view.hidden = i !== index;
      controls.children[i].setAttribute('aria-pressed', String(i === index));
    });
  }

  views.forEach(function (view, index) {
    var button = document.createElement('button');
    button.type = 'button';
    button.textContent = view.dataset.view;
    button.addEventListener('click', function () { show(index); });
    controls.appendChild(button);
  });
  tour.prepend(controls);
  show(0);
})();
