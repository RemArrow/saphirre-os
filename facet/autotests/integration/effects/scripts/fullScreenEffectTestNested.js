var nested = false;
function fullScreenAnimation(type, to) {
    return animate({window: effects.stackingOrder[0], duration: 1000, type: type, to: to, fullScreen: true});
}
effects.desktopChanged.connect(function() {
    fullScreenAnimation(Effect.Scale, 1.4);
});
effects.hasActiveFullScreenEffectChanged.connect(function() {
    if (effects.hasActiveFullScreenEffect && !nested) {
        nested = true;
        cancel(fullScreenAnimation(Effect.Opacity, 0.5));
    }
});
